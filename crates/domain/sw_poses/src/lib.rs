//! Pose sets: the joints of a robot of the project bound to tracks, and the pose at a time (FILE-31).
//!
//! A pose set is a KDL text in the project ([kept], [text]). It names a robot file ([robot]) and binds joints and the base to
//! numbers of tracks ([bound]). [moment] reads all of them at one time and works out the pose, and [ghost] a second one to
//! compare it with, whose largest error [worst] finds. [import] looks at a robot or a mesh of this computer before it is taken in,
//! and [meshes] reads the meshes a robot names. [shown] binds what is drawn beside the pose: [arrows], [colours] and the path of a
//! point, [trace], over a [span]. [find] works out from a move which number moves a joint, and how.

pub mod arrows;
pub mod bound;
pub mod colours;
mod convention;
pub mod find;
#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
pub mod ghost;
pub mod import;
pub mod kept;
pub mod meshes;
pub mod moment;
mod quantity;
pub mod robot;
pub mod shown;
pub mod span;
pub mod text;
pub mod trace;
mod units;
pub mod worst;

pub use sw_track_reads::source_in_file;

use sw_actors::clipped;
use sw_poses_api::{POSE_WHY_MAX, PoseErrorOwned};
use ww_api::prelude::MaxLen;

/// The kind of the Robot view in a layout, opened on a pose set.
pub const ROBOT_VIEW: &str = "robot";

/// What a call of this crate answers.
pub type Answer<T> = Result<T, PoseErrorOwned>;

/// `text` as an answer holds it, cut where it is longer than `N` bytes.
pub(crate) fn short<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(clipped(text, N)).expect("clipped to its most")
}

/// Why a binding does not fit.
fn unfit(why: &str) -> PoseErrorOwned {
    PoseErrorOwned::BadBinding { why: short::<POSE_WHY_MAX>(why) }
}
