//! The steps on curves that come with the app (DATA-16), behind the contract a module has: the app runs its own and those
//! of a module alike.
//!
//! The mathematics is `eventfull_curve`. A file per step gives it settings with units and ranges, a sentence on when it
//! misleads, and notes on what it found.

mod baseline;
mod line;

pub use baseline::{BaselineSettings, BaselineSettingsOwned};

use eventfull_step_module::Module;

/// The id of the module, which its settings groups start with.
pub const MODULE: &str = "tech.vhrd.scopewright-steps";

/// The app's own steps.
pub fn built_in() -> Module {
    Module::new(MODULE, "Steps on curves", env!("CARGO_PKG_VERSION"), "MIT OR Apache-2.0")
        .group::<BaselineSettingsOwned>()
        .step(baseline::Baseline)
}
