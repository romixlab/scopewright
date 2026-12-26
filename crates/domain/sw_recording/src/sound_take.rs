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
//! number, one more than the highest of the role's takes on the project's tapes. Its channels go onto the tracks the
//! role's layout says, those of the role's last take or its own (TL-296). The endpoint's server keeps how the
//! take stands for its clients.
//!
//! A take whose device goes begins again once the device is back, onto the same tracks (REC-19, [resume]). One that ends
//! by itself for another reason ends the recording of its source.

mod names;
mod onto;
mod resume;

use crate::host::{RecordHost, RecordedSession};
use crate::marks;
use eventfull_audio_in::{EventOwned, NoticeOwned, StopCauseOwned, TakeOwned};
use eventfull_audio_record::{Recorder, RecorderOptions, Recording, Route, Spread};
use futures_channel::oneshot;
use names::Names;
use resume::Keeper;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use sw_api_types::{RunId, SourceRefOwned, TapeId};
use sw_capture::eventfull_store::Store;
use sw_capture::{CaptureError, Captures, ClockKey, FactRef, Tick, TrackId};
use sw_devices::{SoundError, SoundInput, SoundOpened};
use sw_items::tape::FILE_NAME_MAX;
use sw_jobs::Host as _;
use sw_session::{Joins, Recorded, RunKind};
use sw_session_api::{TakeLayoutOwned, TakeSpread};
use sw_session_host::lock::locked;
use sw_sound::TakeName;
use sw_sound_take::{Gaps, SoundTake, SoundTakeError, TakeCalls, Taken, Tally};
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;
use ww_si::units::{Channel, Item};
use ww_si::{Count, Nanos};

/// A sound card's input picked for a recording.
struct Card<H> {
    /// The process it is recorded in.
    process: Weak<H>,
    /// The role it is under.
    role: String,
    /// The name its tracks get: the person's of the device, else its product.
    name: String,
    /// Its endpoint, which keeps what the take tells.
    input: Arc<dyn SoundInput>,
    /// How its takes are laid out on tracks.
    layout: TakeLayoutOwned,
}

impl<H> Clone for Card<H> {
    fn clone(&self) -> Self {
        Self {
            process: self.process.clone(),
            role: self.role.clone(),
            name: self.name.clone(),
            input: Arc::clone(&self.input),
            layout: self.layout.clone(),
        }
    }
}

/// A sound card's input opened for a take.
pub(crate) struct Opened<H> {
    card: Card<H>,
    /// Its stream, and what it is and how it was set.
    opened: SoundOpened,
}

/// The takes of a session.
#[derive(Default)]
pub struct Takes {
    /// Those of its recording, until it stops.
    held: Mutex<Vec<Held>>,
    /// The gaps of the last take of each card that began here, by the card's role.
    gaps: Mutex<BTreeMap<String, Tally>>,
    names: Names,
}

impl Takes {
    /// The take that `run` of `store` is; `None` for a file's.
    pub(crate) fn name(&self, store: &Store, run: RunId) -> Option<TakeName> {
        self.names.of(store, run)
    }

    /// The gaps of take `number` of the card under `role`; `None` for one that did not begin here.
    pub(crate) fn gaps(&self, role: &str, number: Count<Item, u32>) -> Option<Gaps> {
        let tallies = locked(&self.gaps);
        tallies.get(role).filter(|tally| tally.number == number).map(|tally| tally.gaps)
    }

    /// Whether take `number` of the card under `role` began on other tracks than the take before, which it goes on with.
    pub(crate) fn is_apart(&self, role: &str, number: Count<Item, u32>) -> bool {
        locked(&self.gaps).get(role).is_some_and(|tally| tally.number == number && tally.apart)
    }

    /// Adds up what `take` of the card under `role` tells of its gaps.
    fn hear(&self, role: &str, take: &TakeOwned) {
        if let Some(tally) = locked(&self.gaps).get_mut(role).filter(|tally| tally.number == take.number) {
            tally.hear(take);
        }
    }
}

/// A source that records in takes: the one that runs, or the last one while its device is away.
struct Held {
    role: String,
    /// Tells it from a later recording of the same source.
    id: Arc<()>,
    take: SoundTake,
    /// Ends the work that keeps it going, as it drops.
    _until: oneshot::Sender<()>,
}

impl Held {
    /// Its role and its take, no longer kept going.
    fn into_take(self) -> (String, SoundTake) {
        (self.role, self.take)
    }
}

/// The device of a take went, and with it the take.
struct Gone {
    /// Whether the take left a run on its tape.
    placed: bool,
}

/// Opens `input`, the sound card's input under `role`, at the format and period set on it, for a take laid out as the
/// person set it.
///
/// # Errors
///
/// [Error::unavailable] with the reason: no format set, a notice that keeps the recording from starting, or the
/// device's refusal.
pub(crate) fn open<H: RecordHost>(process: &Arc<H>, role: &str, input: &Arc<dyn SoundInput>) -> Result<Opened<H>, Error> {
    let card = Card {
        process: Arc::downgrade(process),
        role: role.to_owned(),
        name: device_name(&**process, role),
        input: Arc::clone(input),
        layout: crate::take_layout::of(&**process, role),
    };
    match card.input.open() {
        Ok(opened) => Ok(Opened { card, opened }),
        Err(error) => Err(refused(role, &error)),
    }
}

/// The person's name of the device under `role`, else its product; the role for a device without either.
fn device_name<H: RecordHost>(process: &H, role: &str) -> String {
    let origin = crate::hub::origin(process, role);
    let name = origin.and_then(|origin| origin.label.or(Some(origin.product)));
    name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| role.to_owned())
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
pub(crate) fn begin<H: RecordHost>(session: &Arc<H::Session>, tape: TapeId, opened: Vec<Opened<H>>) -> Result<(), Error> {
    let mut begun = Vec::with_capacity(opened.len());
    for opened in opened {
        let card = opened.card.clone();
        match take(session, tape, opened) {
            Ok((take, gone)) => begun.push((card, take, gone)),
            Err(error) => {
                stop_all(begun.into_iter().map(|(card, take, _)| (card.role, take)));
                return Err(Error::unavailable(format!("{} is not recorded: {error}", card.role)));
            }
        }
    }
    for (card, take, gone) in begun {
        let (until, ended) = oneshot::channel();
        let keeper = Keeper::new(session, tape, card);
        // held first: a keeper goes on only with a source that is held
        locked(&session.takes().held).push(Held {
            role: keeper.role().to_owned(),
            id: keeper.id(),
            take,
            _until: until,
        });
        keeper.keep(session, gone, ended);
    }
    Ok(())
}

/// Begins the take of `opened`, placed where the session's clock stands as it starts, and tells once its device went.
/// A take that ends otherwise drops the sender.
fn take<H: RecordHost>(
    session: &Arc<H::Session>,
    tape: TapeId,
    opened: Opened<H>,
) -> Result<(SoundTake, oneshot::Receiver<Gone>), SoundTakeError> {
    let Opened { card, opened } = opened;
    let Card { process, role, name: label, input, layout } = card;
    let SoundOpened { stream, source } = opened;
    let (nonce, captures) = {
        let mut tapes = session.tapes();
        (tapes.take_nonce(), tapes.captures().clone())
    };
    let store = Arc::clone(captures.store());
    // the wall time of the start tells this stream's clock from the endpoint's others
    let epoch = captures.session().wall_zero().0.saturating_add(session.clock().now().raw()).cast_unsigned();
    let last = last_take(&**session, &store, &role);
    let number = Count::new(last.map_or(0, |(number, _)| number.get()).saturating_add(1));
    let take = TakeName { role: role.clone(), number };
    let mut options = RecorderOptions::new(captures.run_options(nonce), epoch);
    // the lanes say which device they are from
    options.label = label;
    options.number = number;
    options.route = route(&layout);
    let tracks = onto::of(process.upgrade().as_deref(), &store, (&source, number, last.map(|(_, run)| run)), &layout)?;
    options.begun_by = tracks.begun_by;
    options.tracks_of = tracks.of;
    options.application = sw_sound::card_source(&source, &take, held(&layout, source.stream.format.channels))
        .and_then(|card| sw_sound::source_item(&card).ok());
    let name = MaxLen::new(sw_actors::clipped(&source.endpoint.name, FILE_NAME_MAX)).ok();
    let place = Place {
        session: Arc::downgrade(session),
        tape,
        captures,
        clock: Arc::new(OnceLock::new()),
        open: Arc::new(OnceLock::new()),
        role,
        name,
    };
    let (stands, refused) = (place.clone(), place.clone());
    let keeper = Arc::clone(&input);
    // each card once, so this holds no more than the devices of the bench
    locked(&session.takes().gaps).insert(place.role.clone(), Tally::new(number, tracks.apart));
    let (of, hears) = (place.session.clone(), place.role.clone());
    let went = Arc::new(AtomicBool::new(false));
    let told = Arc::clone(&went);
    let (gone, going) = oneshot::channel();
    let calls = TakeCalls {
        stands: Box::new(move |recorder, before| stands.stands(recorder, before)),
        notice: Box::new(move |notice| {
            if device_gone(&notice) {
                told.store(true, Ordering::Relaxed);
            }
            input.tell(notice);
        }),
        so_far: Box::new(move |take| {
            if let Some(session) = of.upgrade() {
                session.takes().hear(&hears, &take);
            }
            keeper.keep_take(take);
        }),
        done: Box::new(move |ended| {
            let placed = place.ended(ended);
            // the same thread told the notices
            if went.load(Ordering::Relaxed) {
                // a recording stopped meanwhile listens no more
                gone.send(Gone { placed }).ok();
            }
        }),
    };
    let take = SoundTake::begin(&store, (stream, &source), options, calls).inspect_err(|_| refused.take_back())?;
    Ok((take, going))
}

/// Whether `notice` tells that a stream ended as its device went.
fn device_gone(notice: &NoticeOwned) -> bool {
    matches!(notice, NoticeOwned::Stream { event: EventOwned::Stopped { cause: StopCauseOwned::DeviceGone } })
}

/// Which channels of the card go onto which tracks, as `layout` says.
fn route(layout: &TakeLayoutOwned) -> Route {
    let spread = match layout.spread {
        TakeSpread::Apart => Spread::Apart,
        TakeSpread::Together | TakeSpread::Unknown(_) => Spread::Together,
    };
    Route { spread, off: layout.off.iter().copied().collect() }
}

/// How many of the card's `channels` each track of a take laid out as `layout` holds.
fn held(layout: &TakeLayoutOwned, channels: Count<Channel, u16>) -> Count<Channel, u16> {
    if layout.spread == TakeSpread::Apart {
        return Count::new(1);
    }
    let off = |channel: &u16| layout.off.iter().any(|off| off.get() == *channel);
    let on = (0..channels.get()).filter(|channel| !off(channel)).count();
    Count::new(u16::try_from(on).expect("no more than the card's channels"))
}

/// The last take of `role` on the project's tapes, its number the highest, and its run.
pub(crate) fn last_take<S: RecordedSession>(session: &S, store: &Store, role: &str) -> Option<(Count<Item, u32>, RunId)> {
    let runs: Vec<_> = {
        let tapes = session.tapes();
        let runs = tapes.list().iter().flat_map(|tape| tape.runs());
        runs.filter(|run| run.kind() == RunKind::File).map(|run| run.id()).collect()
    };
    let takes = runs.into_iter().filter_map(|run| {
        let take = session.takes().name(store, run).filter(|take| take.role == role)?;
        Some((take.number, run))
    });
    takes.max_by_key(|(number, _)| number.get())
}

/// Where a take's run goes: on the session's clock while it records, on a tape once it ends.
struct Place<S> {
    session: Weak<S>,
    tape: TapeId,
    /// The captures the run is in.
    captures: Captures,
    /// The clock the run counts on, once it is set on the session's.
    clock: Arc<OnceLock<ClockKey>>,
    /// The open put that shows the run while it records, and its tracks.
    open: Arc<OnceLock<(FactRef, Vec<TrackId>)>>,
    role: String,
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
        let zero = Tick(session.clock().now().raw().saturating_sub(before.get()));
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

    /// Adds the run of `taken` to its tape, also that of a take that failed, or logs why there is none; whether it did.
    fn ended(self, taken: Taken) -> bool {
        if let Some(error) = &taken.failed {
            marks::sound_ended_early(&self.role, error);
        }
        let Some(session) = self.session.upgrade() else { return false };
        if !Arc::ptr_eq(session.tapes().captures().store(), self.captures.store()) {
            self.failed(&"its project closed as the take began");
            return false;
        }
        let run = taken.run;
        let recording = Recording::open(self.captures.store(), run).ok();
        let Some((tracks, span)) = recording.and_then(|recording| Some((recording.tracks().all(), recording.span()?))) else {
            self.failed(&"no frame came before the take ended");
            return false;
        };
        let recorded = Recorded { run, tracks: &tracks, clock: taken.clock, span };
        let placed = session.change_tapes(|tapes| tapes.add_recorded(recorded, Joins::Tape(self.tape), self.name.clone()));
        match placed {
            Ok(_) => {
                self.close();
                true
            }
            Err(error) => {
                marks::sound_not_placed(&self.role, &error);
                // its clock stays where it stands: the recording is offered on no tape with its time (REC-24)
                self.close();
                false
            }
        }
    }
}

/// Stops every take of `session` and waits until each wrote what came before the stop and placed its run. The
/// caller holds no lock of the session: a take places its run through the tapes.
pub fn stop<S: RecordedSession>(session: &S) {
    let takes = core::mem::take(&mut *locked(&session.takes().held));
    stop_all(takes.into_iter().map(Held::into_take));
}

/// Stops the takes of `session` whose source is among `sources` and waits as [stop] does; gives the sources stopped.
pub(crate) fn stop_some<S: RecordedSession>(session: &S, sources: &[SourceRefOwned]) -> Vec<SourceRefOwned> {
    let stopping: Vec<Held> = {
        let mut takes = locked(&session.takes().held);
        let (stopping, kept) = core::mem::take(&mut *takes)
            .into_iter()
            .partition(|held| sources.contains(&sound_source(&held.role)));
        *takes = kept;
        stopping
    };
    let stopped = stopping.iter().map(|held| sound_source(&held.role)).collect();
    stop_all(stopping.into_iter().map(Held::into_take));
    stopped
}

/// The sources the takes of `session` record, those that wait for their device too.
pub(crate) fn recorded<S: RecordedSession>(session: &S) -> Vec<SourceRefOwned> {
    locked(&session.takes().held).iter().map(|held| sound_source(&held.role)).collect()
}

/// The one source of the sound card's input under `role`.
fn sound_source(role: &str) -> SourceRefOwned {
    sw_session_host::recorders::source_ref(role, &crate::sources::samples())
}

/// Stops `takes`, each with its role: all are asked first, so they end together, then each is waited for.
fn stop_all(takes: impl Iterator<Item = (String, SoundTake)>) {
    let takes: Vec<_> = takes.collect();
    for (_, take) in &takes {
        take.ask_stop();
    }
    for (role, take) in takes {
        if let Err(error) = take.stop() {
            marks::sound_not_placed(&role, &error);
        }
    }
}
