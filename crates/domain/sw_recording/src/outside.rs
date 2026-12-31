//! A source outside the devices in a recording, such as the network cards of this PC (NET-8): whoever records it brings the
//! take, and this keeps it among the takes of the session, so that a stop of the recording stops it too.
//!
//! It starts a recording or joins the one that runs. Its run counts on a clock of the time of day, set on the session's as the
//! take begins. It shows while it records, and joins the tape as a sound card's take does once it ends (DEV-19).

use crate::host::{RecordHost, RecordedSession};
use crate::marks;
use crate::placed::Place;
use crate::record::{running, start};
use crate::stop::stop_source;
use crate::takes::Outside;
use std::sync::{Arc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};
use sw_actors::ProjectKey;
use sw_api_types::{RunId, SourceRefOwned, TapeRun};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, ClockKey, Tick, TickSpan, TrackId};
use sw_capture_api::CaptureError;
use sw_jobs::Host as _;
use sw_session::{Joins, Recorded, Stopped};
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};

/// A take of a source outside the devices that runs.
///
/// Dropping it ends it, with nobody waiting for its end.
pub trait OutsideTake: Send {
    /// Asks it to end, and does not wait.
    fn ask_stop(&self);

    /// Asks it to end and waits until its run is on its tape, but no more than a moment: it goes on by itself then.
    fn stop(self: Box<Self>);
}

/// Where the run of a take of a source outside the devices goes.
pub struct OutsidePlace<H: RecordHost> {
    process: Weak<H>,
    place: Place<H::Session>,
    at: TapeRun,
    source: SourceRefOwned,
    /// Tells the take from a later one of the same source.
    id: Arc<()>,
    nonce: u64,
    clock: ClockKey,
    /// Where the time of day 0 stands on the session's clock.
    zero: Tick,
    /// The time of day as it began.
    began: Tick,
}

impl<H: RecordHost> OutsidePlace<H> {
    /// The captures its run goes into.
    pub fn captures(&self) -> &Captures {
        &self.place.captures
    }

    /// The tape and the run of the recording it is part of.
    pub fn at(&self) -> TapeRun {
        self.at
    }

    /// What tells its run from the others.
    pub fn nonce(&self) -> u64 {
        self.nonce
    }

    /// The key of the clock its run counts on: nanoseconds of the time of day since 1970 (UTC).
    pub fn clock(&self) -> ClockKey {
        self.clock
    }

    /// Shows `run` on the timeline while it records, once it has tracks. Called again it does nothing.
    pub fn show(&self, run: RunId) {
        if self.place.is_shown() {
            return;
        }
        let tracks = self.tracks(run);
        if tracks.is_empty() {
            return;
        }
        if let Err(error) = self.place.stand((run, tracks), self.clock, (self.zero, self.began)) {
            marks::sound_not_placed(&self.place.role, &error);
        }
    }

    /// The tracks of `run` that are lanes.
    fn tracks(&self, run: RunId) -> Vec<TrackId> {
        let store = self.place.captures.store();
        let (Ok(described), Ok(own)) = (store.described(run), store.own_tracks(run)) else {
            return Vec::new();
        };
        described.tracks.values().map(track_def_id).filter(|track| !own.contains(track)).collect()
    }

    /// Puts what the take `wrote`, a run and the time it covers on its clock, onto the tape of the recording. The take is over:
    /// call [Self::ended] after it.
    pub fn put(&self, wrote: Option<(RunId, TickSpan)>) {
        let wrote = wrote.map(|(run, span)| (run, span, self.tracks(run)));
        if let Some((run, _, _)) = &wrote {
            self.show(*run);
        }
        let recorded = wrote
            .as_ref()
            .map(|(run, span, tracks)| Recorded { run: *run, tracks, clock: self.clock, span: *span });
        self.place.add(recorded.filter(|recorded| !recorded.tracks.is_empty()));
    }

    /// Ends the recording of the source, where the take ended by itself.
    pub fn ended(&self) {
        let (Some(process), Some(session)) = (self.process.upgrade(), self.place.session.upgrade()) else {
            return;
        };
        let is_held = locked(&session.takes().outside).iter().any(|held| Arc::ptr_eq(&held.id, &self.id));
        if is_held {
            stop_source(&*process, &session, self.source.clone(), Stopped::Asked);
        }
    }
}

/// Records `source` in the project and the session of `of`: starts a recording or joins the one that runs. `begins` starts
/// the take, whose run is called `name` on its tape; it runs until a stop.
///
/// # Errors
///
/// It records already, the project closed, or the take did not begin: nothing is recorded of it then.
pub fn begin<H: RecordHost>(
    process: &Arc<H>,
    of: &(ProjectKey, Arc<H::Session>),
    (source, name): (SourceRefOwned, &str),
    begins: impl FnOnce(OutsidePlace<H>) -> Result<Box<dyn OutsideTake>, Error>,
) -> Result<TapeRun, CallError<CaptureError>> {
    let session = &of.1;
    if crate::stop::recorded(&**session).contains(&source) {
        return Err(CallError::Api(CaptureError::Recording));
    }
    let (at, started) = start(of, (Joins::Gathering, running(&**session)), Vec::new())?;
    let (nonce, captures) = {
        let mut tapes = session.tapes();
        (tapes.take_nonce(), tapes.captures().clone())
    };
    let began = time_of_day();
    let id = Arc::new(());
    let place = OutsidePlace {
        process: Arc::downgrade(process),
        clock: captures.file_clock(nonce),
        place: Place::new(session, (at.tape, captures), source.role.0.to_string(), name),
        at,
        source: source.clone(),
        id: Arc::clone(&id),
        nonce,
        zero: Tick(session.clock().now().raw().saturating_sub(began.0)),
        began,
    };
    // held first: a take that ends at once finds itself
    locked(&session.takes().outside).push(Outside { source, id: Arc::clone(&id), take: None });
    let take = begins(place).inspect_err(|_| {
        locked(&session.takes().outside).retain(|held| !Arc::ptr_eq(&held.id, &id));
        session.change_tapes(|tapes| started.undo(tapes, session.clock().now()));
    })?;
    let stopped = {
        let mut takes = locked(&session.takes().outside);
        match takes.iter_mut().find(|held| Arc::ptr_eq(&held.id, &id)) {
            Some(held) => {
                held.take = Some(take);
                None
            }
            None => Some(take),
        }
    };
    // a stop came before the take began
    if let Some(take) = stopped {
        take.stop();
    }
    session.note(ChangeKind::Capture);
    Ok(at)
}

/// The time of day in nanoseconds since 1970 (UTC), by the PC's clock.
fn time_of_day() -> Tick {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Tick(i64::try_from(since.as_nanos()).unwrap_or(i64::MAX))
}
