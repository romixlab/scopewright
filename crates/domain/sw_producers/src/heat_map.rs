//! The heat map of an events track (TL-264): eventfull's histogram producer (its AX-34) run over any events track of
//! the store (decoded frames, bursts, log lines), its result a run of the same store whose grid track counts the events
//! per bin of a field and per window. The run adds its grid track with the first window.

use super::follow::Follow;

pub use eventfull_histogram::SettingsOwned as HeatMapSettings;

/// The heat map of an events track being counted.
pub type HeatMap = Follow<eventfull_histogram::Producer>;
