//! The filter track of an events track (TL-263): eventfull's filter producer (its AX-33) run over any events track of
//! the store (decoded frames, bursts, log lines), its result a run of the same store whose events track holds the
//! input's events whose field passes, as they are. The run adds its events track when it begins.

use super::follow::Follow;

pub use eventfull_filter::SettingsOwned as FilterSettings;

/// The filter track of an events track being written.
pub type Filter = Follow<eventfull_filter::Producer>;
