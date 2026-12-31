//! Where the run of a take goes: on the session's clock while it records, on a tape once it ends.

use crate::host::RecordedSession;
use crate::marks;
use std::sync::{Arc, OnceLock, Weak};
use sw_api_types::{RunId, TapeId};
use sw_capture::{CaptureError, Captures, ClockKey, FactRef, Tick, TrackId};
use sw_items::tape::FILE_NAME_MAX;
use sw_session::{Joins, Recorded};
use ww_api::prelude::MaxLen;

/// Where a take's run goes: on the session's clock while it records, on a tape once it ends.
pub(crate) struct Place<S> {
    pub(crate) session: Weak<S>,
    pub(crate) tape: TapeId,
    /// The captures the run is in.
    pub(crate) captures: Captures,
    /// The clock the run counts on, once it is set on the session's.
    clock: Arc<OnceLock<ClockKey>>,
    /// The open put that shows the run while it records, and its tracks.
    open: Arc<OnceLock<(FactRef, Vec<TrackId>)>>,
    pub(crate) role: String,
    name: Option<MaxLen<String, FILE_NAME_MAX>>,
}

impl<S> Clone for Place<S> {
    fn clone(&self) -> Self {
        Self {
            session: self.session.clone(),
            tape: self.tape,
            captures: self.captures.clone(),
            clock: Arc::clone(&self.clock),
            open: Arc::clone(&self.open),
            role: self.role.clone(),
            name: self.name.clone(),
        }
    }
}

impl<S: RecordedSession> Place<S> {
    /// The place of a take of `role` in `session` that joins `tape`, its run in `captures` and called `name` there.
    pub(crate) fn new(session: &Arc<S>, (tape, captures): (TapeId, Captures), role: String, name: &str) -> Self {
        Self {
            session: Arc::downgrade(session),
            tape,
            captures,
            clock: Arc::default(),
            open: Arc::default(),
            role,
            name: MaxLen::new(sw_actors::clipped(name, FILE_NAME_MAX)).ok(),
        }
    }

    /// The place of the next take of the same source, on the same tape.
    pub(crate) fn again(&self) -> Self {
        Self { clock: Arc::default(), open: Arc::default(), ..self.clone() }
    }

    /// What its run is called on the tape.
    pub(crate) fn name(&self) -> &str {
        self.name.as_ref().map_or(self.role.as_str(), |name| name.as_str())
    }

    /// Sets `clock`, which `run` counts on, on the session's, its tick 0 at `zero`, and shows `tracks` of the run from
    /// tick `since` on. Called again, it sets the clock alone.
    ///
    /// # Errors
    ///
    /// The store refuses it.
    pub(crate) fn stand(
        &self,
        (run, tracks): (RunId, Vec<TrackId>),
        clock: ClockKey,
        (zero, since): (Tick, Tick),
    ) -> Result<(), CaptureError> {
        self.captures.place_file(clock, zero)?;
        self.clock.get_or_init(|| clock);
        if self.open.get().is_none() {
            let put = self.captures.show_open(run, &tracks, (clock, since))?;
            self.open.get_or_init(|| (put, tracks));
        }
        Ok(())
    }

    /// Whether the run shows while it records.
    pub(crate) fn is_shown(&self) -> bool {
        self.open.get().is_some()
    }

    /// Takes back the open put that showed the run while it recorded.
    fn close(&self) {
        let Some((put, tracks)) = self.open.get() else { return };
        if let Err(error) = self.captures.withdraw(*put, tracks) {
            marks::sound_not_placed(&self.role, &error);
        }
    }

    /// Takes back what shows the run and where its clock stands, for a take that leaves no run on a tape.
    pub(crate) fn take_back(&self) {
        self.close();
        let Some(&clock) = self.clock.get() else { return };
        if let Err(error) = self.captures.unplace_file(clock) {
            marks::sound_not_placed(&self.role, &error);
        }
    }

    /// Why the take leaves no run on a tape, logged, what it left on the session taken back.
    fn failed(&self, why: &dyn core::fmt::Display) {
        marks::sound_not_placed(&self.role, why);
        self.take_back();
    }

    /// Adds the `recorded` run of a take that ended to its tape, also that of a take that failed, or logs why there is none;
    /// whether it did.
    pub(crate) fn add(&self, recorded: Option<Recorded<'_>>) -> bool {
        let Some(session) = self.session.upgrade() else { return false };
        if !Arc::ptr_eq(session.tapes().captures().store(), self.captures.store()) {
            self.failed(&"its project closed as the take began");
            return false;
        }
        let Some(recorded) = recorded else {
            self.failed(&"nothing came before the take ended");
            return false;
        };
        let placed = session.change_tapes(|tapes| tapes.add_recorded(recorded, Joins::Tape(self.tape), self.name.clone()));
        if let Err(error) = &placed {
            marks::sound_not_placed(&self.role, error);
        }
        // the clock of one on no tape stays where it stands: the recording is offered with its time (REC-24)
        self.close();
        placed.is_ok()
    }
}
