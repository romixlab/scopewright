//! Pose sets: the joints of a robot of the project bound to tracks, and the pose at a time (FILE-31).
//!
//! A pose set is a KDL text in the project ([kept], [text]). It names a robot file ([robot]) and binds joints and the base to
//! numbers of tracks ([bound]). [moment] reads all of them at one time and works out the pose, and [ghost] a second one to
//! compare it with, whose largest error [worst] finds. [import] looks at a robot or a mesh of this computer before it is taken in,
//! and [meshes] reads the meshes a robot names. [find] works out from a move which number moves a joint, and how.

pub mod bound;
mod convention;
pub mod find;
#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
pub mod ghost;
pub mod import;
pub mod kept;
pub mod meshes;
pub mod moment;
pub mod robot;
pub mod text;
mod units;
pub mod worst;

use sw_actors::clipped;
use sw_poses_api::{POSE_WHY_MAX, PoseErrorOwned};
use ww_api::prelude::MaxLen;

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
