//! Sound cards' inputs in a recording (DEV-19): `capture.record` opens each one picked through the hub's port, and a
//! [SoundTake] records it onto a run of its own while the recording runs; a stop of the recording stops the takes.
//!
//! A take's run counts on the device's clock from its first frame, set on the session's clock where the take started,
//! and joins the recording's tape as a file's run does once the take ends: by a stop, or by itself when the device goes.
//! A take that ended with no frame leaves no run on a tape. What the card is and how it was set goes with the run
//! twice: the recorder keeps the endpoint's source in the run's settings, and its sound item
//! ([sw_sound::card_source]) gives the lane its line and names the take: its role and its number, one more than the
//! highest of the role's takes on the project's tapes. The endpoint's server keeps how the take stands for its clients.

use crate::lock::locked;
use crate::marks;
use crate::state::Session;
use eventfull_audio_record::{RecorderOptions, Recording};
use std::sync::{Arc, Weak};
use sw_api_types::{SessionTime, SourceRefOwned, TapeId};
use sw_capture::eventfull_store::{RunOptions, Store};
use sw_capture::{SoundTake, SoundTakeError, TakeCalls, Taken};
use sw_devices::{SoundError, SoundInput, SoundOpened};
use sw_items::tape::FILE_NAME_MAX;
use sw_session::{Joins, RunKind};
use sw_sound::TakeName;
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// A sound card's input picked for a recording, opened.
pub(crate) struct Opened {
    /// The role it is under.
    role: String,
    /// Its endpoint, which keeps what the take tells.
    input: Arc<dyn SoundInput>,
    /// Its stream, and what it is and how it was set.
    opened: SoundOpened,
}

/// The takes of a session's recording, until it stops.
#[derive(Default)]
pub(crate) struct Takes(std::sync::Mutex<Vec<(String, SoundTake)>>);

/// Opens `input`, the sound card's input under `role`, at the format and period set on it.
///
/// # Errors
///
/// [Error::unavailable] with the reason: no format set, a notice that keeps the recording from starting, or the
/// device's refusal.
pub(crate) fn open(role: &str, input: &Arc<dyn SoundInput>) -> Result<Opened, Error> {
    match input.open() {
        Ok(opened) => Ok(Opened { role: role.to_owned(), input: Arc::clone(input), opened }),
        Err(error) => Err(refused(role, &error)),
    }
}

/// `role`'s input not opened, because of `error`.
fn refused(role: &str, error: &SoundError) -> Error {
    Error::unavailable(format!("{role} is not recorded: {error}"))
}

/// Begins a take of each of `opened` in `session`, its run to join `tape` once it ends. The takes run until [stop];
/// one that does not begin ends the call, the others begun are stopped.
///
/// # Errors
///
/// [Error::unavailable] when a take does not begin: its device refused to start, or no thread was left for it.
pub(crate) fn begin(session: &Arc<Session>, tape: TapeId, opened: Vec<Opened>) -> Result<(), Error> {
    let mut begun = Vec::with_capacity(opened.len());
    for Opened { role, input, opened } in opened {
        match take(session, tape, &role, (input, opened)) {
            Ok(take) => begun.push((role, take)),
            Err(error) => {
                stop_all(begun);
                return Err(Error::unavailable(format!("{role} is not recorded: {error}")));
            }
        }
    }
    locked(&session.takes.0).extend(begun);
    Ok(())
}

/// Begins the take of `opened`, the input under `role`, placed where the session's clock stands as it starts.
fn take(
    session: &Arc<Session>,
    tape: TapeId,
    role: &str,
    (input, opened): (Arc<dyn SoundInput>, SoundOpened),
) -> Result<SoundTake, SoundTakeError> {
    let SoundOpened { stream, source } = opened;
    let (nonce, store, wall_zero) = {
        let mut tapes = session.tapes();
        let (store, wall_zero) = (Arc::clone(tapes.captures().store()), tapes.captures().session().wall_zero());
        (tapes.take_nonce(), store, wall_zero)
    };
    let at = session.clock.now();
    // the wall time of the start tells this stream's clock from the endpoint's others
    let epoch = wall_zero.0.saturating_add(at.raw()).cast_unsigned();
    let take = TakeName {
        role: role.to_owned(),
        number: next_number(session, &store, role),
    };
    let mut options = RecorderOptions::new(RunOptions { nonce, ..RunOptions::deterministic() }, epoch);
    options.number = take.number;
    options.application = sw_sound::card_source(&source, &take).and_then(|card| sw_sound::source_item(&card).ok());
    let name = MaxLen::new(sw_actors::clipped(&source.endpoint.name, FILE_NAME_MAX)).ok();
    let place = Place {
        session: Arc::downgrade(session),
        tape,
        at,
        role: role.to_owned(),
        name,
    };
    let keeper = Arc::clone(&input);
    let calls = TakeCalls {
        notice: Box::new(move |notice| input.tell(notice)),
        so_far: Box::new(move |take| keeper.keep_take(take)),
        done: Box::new(move |ended| place.ended(ended)),
    };
    SoundTake::begin(&store, (stream, &source), options, calls)
}

/// The number of the next take of `role`: one more than the highest on the project's tapes, 1 for the first.
fn next_number(session: &Session, store: &Store, role: &str) -> Count<Item, u32> {
    let runs: Vec<_> = {
        let tapes = session.tapes();
        let runs = tapes.list().iter().flat_map(|tape| tape.runs());
        runs.filter(|run| run.kind() == RunKind::File).map(|run| run.id()).collect()
    };
    let numbers = runs.into_iter().filter_map(|run| {
        let source = sw_sound::source_of(&store.run_record(run).ok()?)?;
        TakeName::of(&source).filter(|take| take.role == role).map(|take| take.number.get())
    });
    Count::new(numbers.max().unwrap_or(0).saturating_add(1))
}

/// Where a take's run goes once it ends.
struct Place {
    session: Weak<Session>,
    tape: TapeId,
    at: SessionTime,
    role: String,
    name: Option<MaxLen<String, FILE_NAME_MAX>>,
}

impl Place {
    /// Places the run of a take that `ended` on its tape, or logs why there is none.
    fn ended(self, ended: Result<Taken, SoundTakeError>) {
        let Some(session) = self.session.upgrade() else { return };
        let taken = match ended {
            Ok(taken) => taken,
            Err(error) => return marks::sound_not_placed(&self.role, &error),
        };
        let run = taken.finished.run;
        let store = Arc::clone(session.tapes().captures().store());
        let Some(span) = Recording::open(&store, run).ok().and_then(|recording| recording.span()) else {
            return marks::sound_not_placed(&self.role, &"no frame came before the take ended");
        };
        let placed = session
            .change_tapes(|tapes| tapes.add_recorded((run, taken.clock), (self.at, span), Joins::Tape(self.tape), self.name.clone()));
        if let Err(error) = placed {
            marks::sound_not_placed(&self.role, &error);
        }
    }
}

/// Stops every take of `session` and waits until each wrote what came before the stop and placed its run. The
/// caller holds no lock of the session: a take places its run through the tapes.
pub(crate) fn stop(session: &Session) {
    let takes = core::mem::take(&mut *locked(&session.takes.0));
    stop_all(takes);
}

/// Stops the takes of `session` whose source is among `sources` and waits as [stop] does; gives the sources stopped.
pub(crate) fn stop_some(session: &Session, sources: &[SourceRefOwned]) -> Vec<SourceRefOwned> {
    let stopping: Vec<(String, SoundTake)> = {
        let mut takes = locked(&session.takes.0);
        let (stopping, kept) = core::mem::take(&mut *takes)
            .into_iter()
            .partition(|(role, _)| sources.contains(&sound_source(role)));
        *takes = kept;
        stopping
    };
    let stopped = stopping.iter().map(|(role, _)| sound_source(role)).collect();
    stop_all(stopping);
    stopped
}

/// The sources the takes of `session` record.
pub(crate) fn recorded(session: &Session) -> Vec<SourceRefOwned> {
    locked(&session.takes.0).iter().map(|(role, _)| sound_source(role)).collect()
}

/// The one source of the sound card's input under `role`.
fn sound_source(role: &str) -> SourceRefOwned {
    crate::sources::source_ref(role, &crate::sources::samples())
}

/// Stops `takes`, each waited for.
fn stop_all(takes: Vec<(String, SoundTake)>) {
    for (role, take) in takes {
        if let Err(error) = take.stop() {
            marks::sound_not_placed(&role, &error);
        }
    }
}
