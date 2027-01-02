//! Robots and orientations over the command API: pose sets and the pose at a time (FILE-31), and how the numbers of a track say
//! an orientation (TL-385).
//!
//! [PosesArea] and [OrientationsLevel] serve over a [PoseHost], the app that serves them. Every call comes through the gate of
//! that app first. Its own windows read a robot with the functions here, such as [posed].

mod host;
mod orientations;
mod poses;

pub use host::{PoseHost, PoseSearches, PoseSession};
pub use orientations::OrientationsLevel;
pub use poses::{Posed, PosesArea, ghosted, posed, standing, takes_robot, traced, with_robot_files};
