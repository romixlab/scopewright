//! Robot files and the poses of a robot (FILE-30).
//!
//! [read] takes a URDF, MJCF or SDF file out of a [Folder] and gives the [Robot] and what of the file was not
//! read; [read_model] takes one of several models in an SDF file. A file of a robot may come from anyone: it has limits
//! on its size, parts and depth, and names files inside its folder only.
//!
//! A [Robot] is parts and the joints between them. [`Robot::pose`] says where every part is for the values of the
//! joints, and how each joint stands:
//!
//! - A value beyond a limit is kept as it is and marked, [`JointState::Beyond`]: hiding it would hide a fault.
//! - A joint without a value is told, [`JointState::Missing`], and what hangs on it is [`Placed::Unknown`]. It is never
//!   taken for a joint at 0.
//!
//! ```
//! use sw_robot::{Axis, Builder, Joint, JointState, JointValue, Kind, Metres, Part, Placed, Position, TurnMost};
//!
//! let mut arm = Builder::new(None);
//! let base = arm.part(Part::default())?;
//! let hand = arm.part(Part::default())?;
//! let mut elbow = Joint::new(base, hand, Kind::Continuous { axis: Axis::Z, most: TurnMost::default() });
//! elbow.origin.at.x = Metres::bounded(0.5);
//! let elbow = arm.joint(elbow)?;
//! let arm = arm.finish()?;
//!
//! let pose = arm.pose(&[])?;
//! assert_eq!(pose.joint(elbow), Some(JointState::Missing));
//! assert!(matches!(pose.part(hand), Some(Placed::Unknown { .. })));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! X, Y and Z are as the file has them; a robot usually looks along X with Z up. Places are seen from the root part.

mod build;
mod error;
mod file_path;
mod folder;
mod mjcf;
mod notes;
mod package;
mod place;
mod pose;
mod read;
mod sdf;
mod texts;
mod tree;
mod units;
mod urdf;
mod xml;

pub use build::{Builder, DEPTH_MAX, PARTS_MAX, SHAPES_MAX, TreeError};
pub use error::{RobotError, Why};
pub use file_path::{FilePath, PathError, PathFlaw};
#[cfg(not(target_arch = "wasm32"))]
pub use folder::DiskFolder;
pub use folder::{Folder, FolderError, MemoryFolder};
pub use notes::{Note, Notes, What};
pub use place::{Axis, Place, Position, Turn};
pub use pose::{JointState, Placed, Pose, ValueError};
pub use read::{Reading, read, read_model};
pub use tree::{Follow, Form, Joint, JointIndex, JointValue, Kind, Part, PartIndex, Robot, Role, Shape, SlideMost, Span, TurnMost};
pub use units::{Metres, MetresPerSecond, NewtonMetres, Newtons, Radians, RadiansPerSecond};
