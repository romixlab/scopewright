//! What a check on the lane of an analysis reads (SCR-13): a user item, the child of the check's
//! [entry](crate::script_entry), so it is deleted, undone and copied with it.
//!
//! Such a lane is on no tape: an analysis computed it, and may compute it again into another run. So the check names its
//! track, and this item the steps that make that track from a recording. The payload is a [CheckSource] in `shrink_wrap`
//! bytes.

use crate::derived::{PRODUCER_MAX, SETTINGS_MAX};
use eventfull_core::{RunId, TrackId};
use ww_api::prelude::*;

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const CHECK_SOURCE_PATH: &str = "check_source::CheckSource";

/// Most steps from a recording to the lane a check reads.
pub const CHECK_STEPS_MAX: usize = 8;
/// Longest name of the lane a check reads, in bytes.
pub const CHECK_LANE_NAME_MAX: usize = 128;

/// The lane of an analysis that a check reads, and what makes it.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated CheckSourceOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CheckSource<'i> {
    /// What the lane was called when the check was put on it, with its settings in words: "Rate, per 1 s".
    pub name: MaxLen<&'i str, CHECK_LANE_NAME_MAX>,
    /// The recording the first step reads.
    pub run: RunId,
    /// The steps, the one that reads the recording first; the last one makes the lane.
    pub steps: MaxLen<RefVec<'i, CheckStep<'i>>, CHECK_STEPS_MAX>,
    /// Which of the steps was removed from the project, 0 the first; `None` while all are there.
    pub removed: Option<u32>,
}

/// One analysis on the way from a recording to the lane a check reads.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated CheckStepOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CheckStep<'i> {
    /// The eventfull producer that computes it, as its run's record names it: "eventfull_rate".
    pub producer: MaxLen<&'i str, PRODUCER_MAX>,
    /// The producer's settings in shrink_wrap bytes, as its run's record holds them.
    pub settings: MaxLen<RefVec<'i, u8>, SETTINGS_MAX>,
    /// The track it reads: of the recording for the first step, else what the step before it makes.
    pub track: TrackId,
}

/// The source that the item `value` of type `path` of `krate` holds; none for an item of another type, one that does not
/// read, and one without a step.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<CheckSourceOwned> {
    use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
    if krate != crate::ITEMS_CRATE || path != CHECK_SOURCE_PATH {
        return None;
    }
    CheckSourceOwned::from_ww_bytes_owned(value).ok().filter(|source| !source.steps.is_empty())
}

/// The track that step `step` of `source` makes, `lane` the track of its last one.
#[cfg(feature = "std")]
pub fn made_by(source: &CheckSourceOwned, lane: TrackId, step: usize) -> TrackId {
    source.steps.get(step.saturating_add(1)).map_or(lane, |next| next.track)
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

    #[test]
    fn a_source_reads_back_and_one_without_a_step_is_none() {
        let step = CheckStepOwned {
            producer: MaxLen::new("eventfull_rate".to_owned()).expect("short"),
            settings: MaxLen::new(vec![1, 2, 3]).expect("short"),
            track: TrackId(7),
        };
        let source = |steps| CheckSourceOwned {
            name: MaxLen::new("Rate, per 1 s".to_owned()).expect("short"),
            run: RunId { record: [1; 16], nonce: 1 },
            steps: MaxLen::new(steps).expect("a few"),
            removed: Some(0),
        };
        let bytes = |source: &CheckSourceOwned| source.to_ww_bytes_owned().expect("encodes");
        let whole = source(vec![step]);
        assert_eq!(read(crate::ITEMS_CRATE, CHECK_SOURCE_PATH, &bytes(&whole)), Some(whole.clone()));
        assert_eq!(read(crate::ITEMS_CRATE, "Tape", &bytes(&whole)), None, "another type");
        assert_eq!(read(crate::ITEMS_CRATE, CHECK_SOURCE_PATH, &bytes(&source(Vec::new()))), None);
        assert_eq!(made_by(&whole, TrackId(9), 0), TrackId(9), "the last step makes the lane");
    }
}
