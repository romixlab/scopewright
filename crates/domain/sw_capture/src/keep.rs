//! The keep rules of the tracks at work in a capture (REC-27): which track goes into pieces of its own, and which decoder data waits
//! for. The rules themselves are in `sw_keeps`.

use crate::{CaptureError, Captures};
use eventfull_core::{RunId, TrackId};
use eventfull_store::describe::track_def_id;
use sw_keeps::{KeepReader, Keeps, lies_in_file, takes_rule};
use ww_tape::TrackDefOwned;

impl Captures {
    /// The keep rules of the tracks and the decoders these wait for (REC-27).
    pub fn keeps(&self) -> &Keeps {
        &self.keeps
    }

    /// Whether the data lies in files, where a keep rule cannot ask for nothing on the disk.
    pub fn lies_in_file(&self) -> bool {
        lies_in_file(&self.store)
    }

    /// What the decoder `role`, its judges named `name`, tells the tracks `tracks` of `run` it reads: what of them to keep, and how
    /// far it is. `None` when none of them can be let go of.
    pub fn keep_reader(&self, (run, tracks): (RunId, &[TrackId]), (role, name): (&str, &str)) -> Option<KeepReader> {
        let alone: Vec<TrackId> = tracks.iter().copied().filter(|track| self.keeps.is_alone((run, *track))).collect();
        if alone.is_empty() {
            return None;
        }
        // a run without a place on the session's clock is not decoded either
        let place = self.place_of(run).ok().flatten()?;
        let judge = |track: TrackId| Some((track, self.keeps.judge(&self.store, (run, track), (role, name))?));
        let judges: Vec<_> = alone.into_iter().filter_map(judge).collect();
        (!judges.is_empty()).then(|| KeepReader::new(self.keeps.clone(), judges, place.shift))
    }
}

impl crate::Capture {
    /// Whether the track `def`, about to be added, goes into pieces of its own, as it has a keep rule that can take effect: then
    /// [Self::keep_by_rule] is called once it is added.
    pub fn has_rule(&self, def: &TrackDefOwned) -> bool {
        let store = self.store.upgrade();
        takes_rule(def) && store.is_some_and(|store| self.keeps.is_at_work_in(&store, track_def_id(def)))
    }

    /// Puts the track `def`, just added in pieces of its own, under its keep rule.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the rule.
    pub fn keep_by_rule(&mut self, def: &TrackDefOwned) -> Result<(), CaptureError> {
        self.ruled.push(track_def_id(def));
        let Some(store) = self.store.upgrade() else { return Ok(()) };
        Ok(self.keeps.begun(&store, (self.id(), def))?)
    }
}
