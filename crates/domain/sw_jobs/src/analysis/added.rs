//! What the results of a job hold, counted among what scripts and agents add to the session (SCR-1).

use crate::work::Host;
use std::string::ToString as _;
use sw_api_types::{ActorId, RunId};
use sw_capture::Captures;
use sw_capture::eventfull_store::StoreError;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_session::{AddedBy, AddedFull};
use ww_si::Count;
use ww_si::units::Byte;

/// What a run counts for as it begins: its record and its tracks.
pub(crate) const RUN_BYTES: Count<Byte, u64> = Count::new(1 << 10);

/// How much of a result's run is counted.
#[derive(Debug)]
pub(super) struct Added(Count<Byte, u64>);

impl Added {
    /// Counts a run that begins for `actor`; `None` for a person, whose results are not counted.
    ///
    /// # Errors
    ///
    /// [AddedFull] when scripts and agents added what they may.
    pub(super) fn begun<H: Host>(session: &H, actor: ActorId) -> Result<Option<Self>, AddedFull> {
        if !session.is_counted(actor) {
            return Ok(None);
        }
        session.tapes().count_added((AddedBy::Analyses, session.added_max()), RUN_BYTES)?;
        Ok(Some(Self(RUN_BYTES)))
    }

    /// Counts what `run` holds by now beyond what is counted of it.
    ///
    /// # Errors
    ///
    /// Why the job is to end: the session takes no more of it, or the run does not read.
    pub(super) fn grown<H: Host>(&mut self, (session, captures): (&H, &Captures), run: RunId) -> Result<(), String> {
        let held = held(captures, run).map_err(|error| error.to_string())?;
        let more = held.get().saturating_sub(self.0.get());
        if more > 0 {
            session
                .tapes()
                .count_added((AddedBy::Analyses, session.added_max()), Count::new(more))
                .map_err(|full| full.to_string())?;
            self.0 = Count::new(self.0.get().saturating_add(more));
        }
        session.tapes().note_run(run, self.0);
        Ok(())
    }
}

/// The bytes the tracks of `run` take in the store of `captures`, in memory or in its file.
///
/// # Errors
///
/// When the run does not read.
pub(crate) fn held(captures: &Captures, run: RunId) -> Result<Count<Byte, u64>, StoreError> {
    let described = captures.store().described(run)?;
    let reader = captures.store().read_run(run)?;
    let mut held = 0_u64;
    for track in described.tracks.values() {
        let bytes = reader.track_bytes(track_def_id(track))?;
        held = held.saturating_add(bytes.disk.unwrap_or_else(|| bytes.ram()));
    }
    Ok(Count::new(held))
}
