//! Steps for Raman spectra (DATA-22): what the bands of a fit are, and what follows from them.
//!
//! The app knows nothing of Raman spectra. This module takes over after a fit: it gets a table with a row for each band and
//! gives names, ratios, diameters and offsets, each with its error, the source of its formula and the range where it holds.
//! Outside that range a result says so and gives no number. The sources are in `sources.rs` and in the README.

mod axis;
mod convert;
mod input;
mod laser;
mod lines;
mod names;
mod ratio;
mod silicon;
mod sources;
mod tubes;
mod words;

pub use axis::AxisSettings;
pub use laser::LaserSettings;
pub use names::NamesSettings;
pub use ratio::RatioSettings;
pub use silicon::SiliconSettings;
pub use tubes::{TubeRelation, TubesSettings};

use eventfull_step_module::Module;

/// The id of the module, which its settings groups start with.
const MODULE: &str = "tech.vhrd.scopewright-raman";

/// The steps, in the order they are mostly taken.
pub fn module() -> Module {
    Module::new(MODULE, "Raman spectra", env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_LICENSE"))
        .group::<LaserSettings>()
        .group::<SiliconSettings>()
        .group::<AxisSettings>()
        .group::<NamesSettings>()
        .group::<RatioSettings>()
        .group::<TubesSettings>()
        .step(convert::Convert)
        .step(silicon::Silicon)
        .step(axis::Axis)
        .step(names::Names)
        .step(ratio::Ratio)
        .step(tubes::Tubes)
}
