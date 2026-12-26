//! Firmware update: what a device says of its firmware, the steps of an update, each with what it left behind, and the
//! updates of a session.
//!
//! A Portwright takes no image over its API: it restarts into the bootloader of its chip, and the image goes over USB
//! DFU from the PC. [FirmwareUpdater] does that for a kind of device; the app gives the session one. [update] takes
//! one device through the four [Step]s, and a [Desk] holds what a session knows of the latest release and of the
//! devices it updates, one after another.

pub mod desk;
pub mod failure;
#[cfg(feature = "test-support")]
pub mod fake;
pub mod node;
pub mod run;
pub mod told;
pub mod updater;

pub use desk::{Desk, Latest, Listed, Target, Turn};
pub use failure::{Cause, Failure, Flash, Step, Stopped};
#[cfg(feature = "test-support")]
pub use fake::{FakeUpdater, Script};
pub use node::Firmware;
pub use run::{Progress, Run, Stage, update};
pub use updater::{FirmwareUpdater, Release, read_version, version_text};
// the version of a firmware, as the device and a release name it
pub use ww_firmware_info::VersionOwned;
