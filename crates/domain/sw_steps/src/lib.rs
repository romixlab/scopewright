//! The steps on curves that come with the app (DATA-16), behind the contract a module has: the app runs its own and those
//! of a module alike.
//!
//! The mathematics is `eventfull_curve`, and `sw_burst_maths` for bursts. A file per step gives it settings with units and
//! ranges, a sentence on when it misleads, and notes on what it found.

mod baseline;
mod combine;
mod cut;
mod decay;
mod drawn;
mod find;
mod fit;
mod groups;
mod known;
mod line;
mod normalise;
mod resample;
mod ripple;
mod smooth;
mod spikes;
mod units;
mod words;

pub use baseline::{BaselineMethod, BaselineSettings, BaselineSettingsOwned};
pub use combine::CombineSettings;
pub use cut::{CutSettings, CutSettingsOwned};
pub use decay::DecaySettings;
pub use find::FindSettings;
pub use fit::{BandShape, FitSettings, FitSettingsOwned};
pub use groups::{GroupsBy, GroupsSettings};
pub use known::{KnownSettings, KnownSettingsOwned};
pub use normalise::{NormaliseSettings, NormaliseSettingsOwned, NormaliseTo};
pub use resample::{Between, ResampleSettings};
pub use ripple::{RippleSettings, RippleSettingsOwned};
pub use smooth::SmoothSettings;
pub use spikes::{SpikeDirection, SpikesSettings};

use eventfull_step_module::Module;

/// The id of the module, which its settings groups start with.
pub const MODULE: &str = "tech.vhrd.scopewright-steps";

/// The app's own steps, in the order they are mostly taken.
pub fn built_in() -> Module {
    Module::new(MODULE, "Steps on curves", env!("CARGO_PKG_VERSION"), "MIT OR Apache-2.0")
        .group::<SpikesSettings>()
        .group::<CombineSettings>()
        .group::<BaselineSettingsOwned>()
        .group::<SmoothSettings>()
        .group::<RippleSettingsOwned>()
        .group::<NormaliseSettingsOwned>()
        .group::<CutSettingsOwned>()
        .group::<ResampleSettings>()
        .group::<FindSettings>()
        .group::<FitSettingsOwned>()
        .group::<KnownSettingsOwned>()
        .group::<DecaySettings>()
        .group::<GroupsSettings>()
        .step(spikes::Spikes)
        .step(combine::Combine)
        .step(baseline::Baseline)
        .step(smooth::Smooth)
        .step(ripple::Unripple)
        .step(normalise::Normalise)
        .step(cut::Cut)
        .step(resample::Resample)
        .step(find::Find)
        .step(fit::FitBands)
        .step(known::Known)
        .step(decay::DecayOfBursts)
        .step(groups::GroupBursts)
}
