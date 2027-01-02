//! What an earlier version read from the same file: it stored digital signals in other forms, on lanes of their own. So a file
//! that is read again gets lanes beside those, and the person is told.

use std::collections::BTreeSet;
use sw_capture::eventfull_store::Store;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{TrackId, runs_on_timeline};
use sw_data::import::RecordingOwned;
use sw_items::tape::FILE_DIMENSION;
use sw_items::wave::WAVE_LEVELS_PATH;
use ww_tape::{Element, ElementDesc, ItemsOwned, TrackDefOwned, TrackKindOwned};

/// What is said then, behind "read, but ".
pub(crate) const OLDER_LANES: &str = "lanes of an earlier import stay beside it";

/// Whether the project of `store` shows lanes of the file `file` with digital signals that what was `found` does not go on,
/// though it holds the signals in a bank.
pub(crate) fn has_older(store: &Store, found: &RecordingOwned, file: &str) -> bool {
    let has_bank = found.tracks.iter().any(|track| matches!(track.def.kind, TrackKindOwned::Levels(_)));
    if !has_bank {
        return false;
    }
    let own: BTreeSet<TrackId> = found.tracks.iter().map(|track| track_def_id(&track.def)).collect();
    let is_older = |def: &TrackDefOwned| is_of(def, file) && holds_levels(def) && !own.contains(&track_def_id(def));
    let state = store.project().state();
    // a run that does not read shows no lanes
    let mut runs = runs_on_timeline(store, &state).filter_map(|run| store.described(run).ok());
    runs.any(|run| run.tracks.values().any(is_older))
}

fn is_of(def: &TrackDefOwned, file: &str) -> bool {
    def.dimensions.iter().any(|dimension| dimension.name == FILE_DIMENSION && dimension.value == file)
}

/// Whether `def` holds digital levels in a form of an earlier version: a series of bits, or an item for each level.
fn holds_levels(def: &TrackDefOwned) -> bool {
    match &def.items {
        ItemsOwned::Numbers { element, .. } => *element == ElementDesc::of(Element::Bool),
        ItemsOwned::ShrinkWrap(ty) => ty.path == WAVE_LEVELS_PATH,
        _ => false,
    }
}
