//! Live traffic of this PC (NET-8): the packets of network cards and USB buses as the items that a capture file gives.
//!
//! The module opens nothing itself. The app opens the sources that the person set, by the opener [`OPENER`], and hands over the
//! capture as the helper `scopewright-capture` writes it: pcapng, read here as a file is.

mod settings;
mod traffic;

pub use settings::{TrafficSettings, TrafficSettingsOwned};
pub use traffic::{INTERFACES, PACKETS, Traffic};

use eventfull_module_api::{NeedsOwned, PermissionKindOwned, PermissionOwned};
use eventfull_pipeline::Module;
use sw_os_traffic::OPENER;

/// The id of the module, which its settings group starts with.
const MODULE: &str = "tech.vhrd.scopewright-capture";

/// The module with its one source.
pub fn module() -> Module {
    let opens = PermissionOwned {
        required: true,
        kind: PermissionKindOwned::Opener(OPENER.to_owned()),
        reason: "Reads the packets of the network cards and USB buses that you choose, and shows them.".to_owned(),
    };
    Module::new(MODULE, "Live traffic", env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_LICENSE"))
        .needs(NeedsOwned { permissions: vec![opens], ..NeedsOwned::default() })
        .source::<Traffic>()
}
