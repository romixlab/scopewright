//! Where the lane of a track has the band around its curve from (TL-387).

use crate::analysis::runs_over;
use eventfull_core::{RunId, TrackId};
use eventfull_store::Store;
use sw_describe::Describers;
pub use sw_reader::UncertaintyFrom;
use sw_reader::{ItemDecoder, spreads, unit_of};

/// Why a lane has no band.
pub const NO_SOURCE: &str =
    "Nobody says how far off its values may be: its device declares no accuracy, and it is no average that the app computed with its spread";

/// The source of the band of a lane.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    /// Who says how far off the values may be.
    pub from: UncertaintyFrom,
    /// The same in words, with the numbers.
    pub words: String,
}

/// The source of the band of the lane of `track` in `store`: of the newest run that has one. `None` without a source, as for a lane
/// that does not read, which says so itself.
#[must_use]
pub fn band_of(store: &Store, describers: &Describers, track: TrackId) -> Option<Band> {
    let mut runs = runs_over(store, track).into_iter().rev();
    runs.find_map(|run| of_run(store, describers, (run, track)))
}

fn of_run(store: &Store, describers: &Describers, (run, track): (RunId, TrackId)) -> Option<Band> {
    let described = store.described(run).ok()?;
    let def = described.track_by_id(track)?;
    let accuracy = ItemDecoder::stored(def, &described.bundles, describers).ok().and_then(|decoder| decoder.accuracy());
    let from = UncertaintyFrom::of(def, accuracy, &spreads(&described))?;
    Some(Band { from, words: from.words(&unit_of(def)) })
}
