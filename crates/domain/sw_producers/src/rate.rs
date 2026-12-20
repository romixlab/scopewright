//! The rate of an events track (TL-17): eventfull's rate producer (its AX-23) run over any events track of the store
//! (bursts, decoded frames, edges, log lines), its result a run of the same store whose series track counts the
//! events per window. The run adds its series track with the first window.

use super::follow::Follow;

pub use eventfull_rate::SettingsOwned as RateSettings;

/// The rate of an events track being counted.
pub type Rate = Follow<eventfull_rate::Producer>;
