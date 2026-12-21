//! Sound cards' inputs in a recording (DEV-19): `capture.record` opens each one picked through the hub's port, and a
//! [SoundTake] records it onto a run of its own while the recording runs; a stop of the recording stops the takes.
//!
//! A take's run counts on the device's clock from its first frame, set on the session's clock as the take begins and
//! once more as its first block comes, so it draws where it stands while it records (TL-279). While it records it shows
//! over its tracks from its first frame on, with no end; once it ended, over its own span alone, so a card's takes in
//! one session each show (TL-281). It joins the recording's tape as a file's run does once the take ends: by a stop, or
//! by itself when the device goes. A take that ended with no frame leaves no run on a tape, and nothing on the session.
//! What the card is and how it was set goes with the run twice: the recorder keeps the endpoint's source in the run's
//! settings, and its sound item ([sw_sound::card_source]) gives the lane its line and names the take: its role and its
//! number, one more than the highest of the role's takes on the project's tapes. The endpoint's server keeps how the
//! take stands for its clients.

use crate::lock::locked;
use crate::marks;
use crate::state::Session;
use eventfull_audio_record::{Recorder, RecorderOptions, Recording};
use std::sync::{Arc, OnceLock, Weak};
use sw_api_types::{SourceRefOwned, TapeId};
use sw_capture::eventfull_store::{RunOptions, Store};
use sw_capture::{CaptureError, Captures, ClockKey, FactRef, SoundTake, SoundTakeError, TakeCalls, Taken, Tick, TrackId};
use sw_devices::{SoundError, SoundInput, SoundOpened};
use sw_items::tape::FILE_NAME_MAX;
use sw_session::{Joins, Recorded, RunKind};
use sw_sound::TakeName;
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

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
    let (nonce, captures) = {
        let mut tapes = session.tapes();
        (tapes.take_nonce(), tapes.captures().clone())
    };
    let store = Arc::clone(captures.store());
    // the wall time of the start tells this stream's clock from the endpoint's others
    let epoch = captures.session().wall_zero().0.saturating_add(session.clock.now().raw()).cast_unsigned();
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
        captures,
        clock: Arc::new(OnceLock::new()),
        open: Arc::new(OnceLock::new()),
        role: role.to_owned(),
        name,
    };
    let (stands, refused) = (place.clone(), place.clone());
    let keeper = Arc::clone(&input);
    let calls = TakeCalls {
        stands: Box::new(move |recorder, before| stands.stands(recorder, before)),
        notice: Box::new(move |notice| input.tell(notice)),
        so_far: Box::new(move |take| keeper.keep_take(take)),
        done: Box::new(move |ended| place.ended(ended)),
    };
    SoundTake::begin(&store, (stream, &source), options, calls).inspect_err(|_| refused.take_back())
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

/// Where a take's run goes: on the session's clock while it records, on a tape once it ends.
#[derive(Clone)]
struct Place {
    session: Weak<Session>,
    tape: TapeId,
    /// The captures the run is in.
    captures: Captures,
    /// The clock the run counts on, once it is set on the session's.
    clock: Arc<OnceLock<ClockKey>>,
    /// The open put that shows the run while it records, and its tracks.
    open: Arc<OnceLock<(FactRef, [TrackId; 3])>>,
    role: String,
    name: Option<MaxLen<String, FILE_NAME_MAX>>,
}

impl Place {
    /// Sets the clock `recorder`'s run counts on, on the session's, its tick 0 `before` ago, and shows the run from
    /// that tick on.
    fn stands(&self, recorder: &Recorder, before: Nanos<i64>) {
        if let Err(error) = self.place(recorder, before) {
            marks::sound_not_placed(&self.role, &error);
        }
    }

    fn place(&self, recorder: &Recorder, before: Nanos<i64>) -> Result<(), CaptureError> {
        let Some(session) = self.session.upgrade() else { return Ok(()) };
        let clock = recorder.clock().key();
        let zero = Tick(session.clock.now().raw().saturating_sub(before.get()));
        self.captures.place_file(clock, zero)?;
        self.clock.get_or_init(|| clock);
        if self.open.get().is_none() {
            let tracks = recorder.tracks().all();
            let put = self.captures.show_open(recorder.run(), &tracks, (clock, Tick(0)))?;
            self.open.get_or_init(|| (put, tracks));
        }
        Ok(())
    }

    /// Takes back the open put that showed the run while it recorded.
    fn close(&self) {
        let Some((put, tracks)) = self.open.get() else { return };
        if let Err(error) = self.captures.withdraw(*put, tracks) {
            marks::sound_not_placed(&self.role, &error);
        }
    }

    /// Takes back what shows the run and where its clock stands, for a take that leaves no run on a tape.
    fn take_back(&self) {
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

    /// Adds the run of a take that `ended` to its tape, or logs why there is none.
    fn ended(self, ended: Result<Taken, SoundTakeError>) {
        let Some(session) = self.session.upgrade() else { return };
        let taken = match ended {
            Ok(taken) => taken,
            Err(error) => return self.failed(&error),
        };
        let run = taken.finished.run;
        let recording = Recording::open(self.captures.store(), run).ok();
        let Some((tracks, span)) = recording.and_then(|recording| Some((recording.tracks().all(), recording.span()?))) else {
            return self.failed(&"no frame came before the take ended");
        };
        let recorded = Recorded { run, tracks: &tracks, clock: taken.clock, span };
        let placed = session.change_tapes(|tapes| tapes.add_recorded(recorded, Joins::Tape(self.tape), self.name.clone()));
        match placed {
            Ok(_) => self.close(),
            Err(error) => self.failed(&error),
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
