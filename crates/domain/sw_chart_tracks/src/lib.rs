//! Charts of recorded tracks (TL-375): which chart fits a track, the saved description of one, its reading and
//! computing off the UI thread.
//!
//! - [Spec]: what a chart shows, the JSON document a tile saves and an agent writes;
//! - [Preset]: who sends, who gets and what a message is called, for the app's own items;
//! - [Job]: reads the tracks of a [Spec] a step at a time and computes its [Figure];
//! - [Figure]: the chart, the items its marks lead to, and what was read of it;
//! - [chart_of_file]: the same of a network, whose S-parameters a Touchstone file has, not a track;
//! - [offers_of]: the charts a track has, and why it lacks the others.

mod error;
mod fielded;
mod figure;
mod files;
mod job;
mod kind;
mod network;
mod offers;
mod pairing;
mod place;
mod preset;
mod progress;
mod protocol;
mod radio;
mod spec;
mod timing;
mod words;

pub use error::{NoChart, RadioError, SpecError};
pub use figure::{Figure, Lead, Marked, Moments};
pub use files::{ReadError, read_bytes, read_text};
pub use job::{Asked, Job, start_of};
pub use kind::{ChartKind, TRACKS_MAX};
pub use network::{
    Circle, LISTED_MAX, NetworkEnd, NetworkProblem, NetworkSettings, NetworkView, PATH_BYTES_MAX, Sweep, VIEWS, chart_of_file,
};
pub use offers::{CHART_VIEW, ChartOffer, clocks_of, holds_items, holds_samples, lane_of, lanes_of, offers_of, shows};
pub use preset::Preset;
pub use progress::{Progress, READ_A_STEP};
pub use radio::{MASK_POINTS_MAX, MODULATIONS, MaskReference, Modulation, POINTS, RadioSettings};
pub use spec::{Fields, From, SPEC_JSON_MAX, Settings, Spec, VERSION};
pub use timing::{EDGES_TAKEN, EdgesTaken, EyeMask, Hexagon, QUANTITIES, SAMPLES_MAX, TimingSettings};
