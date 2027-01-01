//! Any bytes as the text of a pose set, for the fuzz target and the replay of its corpus.

use sw_poses::text::{read, write};
use sw_poses_api::{POSE_JOINTS_MAX, PoseErrorOwned};

/// Reads bytes as a pose set. One that reads is written, and reads back as it was.
///
/// # Panics
///
/// When it does not, or an error names no place: what the fuzzer looks for.
pub fn check(data: &[u8]) -> bool {
    let Ok(text) = core::str::from_utf8(data) else { return false };
    let set = match read(text) {
        Ok(set) => set,
        Err(PoseErrorOwned::BadText { line, .. }) => {
            assert!(line.get() as usize <= text.matches('\n').count() + 1, "a line the text does not have");
            return false;
        }
        Err(other) => panic!("an error without a place: {other}"),
    };
    assert!(set.joints.len() <= POSE_JOINTS_MAX, "more joints than a set binds");
    assert!(set.setpoints.len() <= set.joints.len(), "a setpoint without a joint");
    // escapes may make a text longer than it was, and then too long
    if let Ok(written) = write(&set) {
        assert_eq!(read(&written).as_ref(), Ok(&set), "it reads back as another set:\n{written}");
    }
    true
}
