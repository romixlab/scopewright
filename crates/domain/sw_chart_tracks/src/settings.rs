//! The settings of the charts that have many: those of timing, of radio signals and of a network.

mod network;
mod radio;
mod timing;

pub(crate) use network::parameter_name;
pub use network::{Circle, LISTED_MAX, NetworkEnd, NetworkSettings, NetworkView, PATH_BYTES_MAX, VIEWS};
pub use radio::{MASK_POINTS_MAX, MODULATIONS, MaskReference, Modulation, POINTS, RadioSettings};
pub use timing::{EDGES_TAKEN, EdgesTaken, EyeMask, Hexagon, QUANTITIES, TimingSettings};
