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
//! A take whose device goes begins again once the device is back, onto the same tracks (REC-19, `resume`). One that ends
//! by itself for another reason ends the recording of its source.

mod onto;
mod resume;

use crate::host::{RecordHost, RecordedSession};
use crate::marks;
use crate::placed::Place;
use crate::state::takes::Held;
pub use crate::state::takes::Takes;
pub use crate::takes::stop;
use eventfull_audio_in::{EventOwned, NoticeOwned, StopCauseOwned};
use eventfull_audio_record::{Recorder, RecorderOptions, Recording, Route, Spread};
use futures_channel::oneshot;
use resume::Keeper;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use sw_api_types::{RunId, TapeId};
use sw_capture::Tick;
use sw_capture::eventfull_store::Store;
use sw_devices::{SoundError, SoundInput, SoundOpened};
use sw_jobs::Host as _;
use sw_session::{Recorded, RunKind};
use sw_session_api::{TakeLayoutOwned, TakeSpread};
use sw_session_host::lock::locked;
use sw_sound::TakeName;
use sw_sound_take::{SoundTake, SoundTakeError, TakeCalls, Taken, Tally};
use wire_weaver::call::Error;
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
/// No format set, a notice that keeps the recording from starting, or the device's refusal.
pub(crate) fn open<H: RecordHost>(process: &Arc<H>, role: &str, input: &Arc<dyn SoundInput>) -> Result<Opened<H>, SoundError> {
    let card = Card {
        process: Arc::downgrade(process),
        role: role.to_owned(),
        name: device_name(&**process, role),
        input: Arc::clone(input),
        layout: crate::take_layout::of(&**process, role),
    };
    let opened = card.input.open()?;
    Ok(Opened { card, opened })
}

/// The person's name of the device under `role`, else its product; the role for a device without either.
fn device_name<H: RecordHost>(process: &H, role: &str) -> String {
    let origin = crate::hub::origin(process, role);
    let name = origin.and_then(|origin| origin.label.or(Some(origin.product)));
    name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| role.to_owned())
}

/// `role`'s input not opened, because of `error`.
pub(crate) fn refused(role: &str, error: &dyn core::fmt::Display) -> Error {
    Error::unavailable(format!("{role} is not recorded: {error}"))
}

/// Begins a take of each of `opened` in `session`, its run to join `tape` once it ends. The takes run until [stop];
/// gives the roles of those that did not begin, with why: the device refused to start, or no thread was left for it.
pub(crate) fn begin<H: RecordHost>(session: &Arc<H::Session>, tape: TapeId, opened: Vec<Opened<H>>) -> Vec<(String, SoundTakeError)> {
    let mut begun = Vec::with_capacity(opened.len());
    let mut refused = Vec::new();
    for opened in opened {
        let card = opened.card.clone();
        match take(session, tape, opened) {
            Ok((take, gone)) => begun.push((card, take, gone)),
            Err(error) => refused.push((card.role, error)),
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
    refused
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
    let place = Place::new(session, (tape, captures), role, &source.endpoint.name);
    let (standing, refused) = (place.clone(), place.clone());
    let keeper = Arc::clone(&input);
    // each card once, so this holds no more than the devices of the bench
    locked(&session.takes().gaps).insert(place.role.clone(), Tally::new(number, tracks.apart));
    let (of, hears) = (place.session.clone(), place.role.clone());
    let went = Arc::new(AtomicBool::new(false));
    let told = Arc::clone(&went);
    let (gone, going) = oneshot::channel();
    let calls = TakeCalls {
        stands: Box::new(move |recorder, before| stands(&standing, recorder, before)),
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
        done: Box::new(move |taken| {
            let placed = ended(&place, &taken);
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

/// Sets the clock `recorder`'s run counts on, on the session's, its tick 0 `before` ago, and shows the run from that tick on.
fn stands<S: RecordedSession>(place: &Place<S>, recorder: &Recorder, before: Nanos<i64>) {
    let Some(session) = place.session.upgrade() else { return };
    let zero = Tick(session.clock().now().raw().saturating_sub(before.get()));
    let run = (recorder.run(), recorder.tracks().all());
    if let Err(error) = place.stand(run, recorder.clock().key(), (zero, Tick(0))) {
        marks::sound_not_placed(&place.role, &error);
    }
}

/// Adds the run of `taken` to its tape, also that of a take that failed, or logs why there is none; whether it did.
fn ended<S: RecordedSession>(place: &Place<S>, taken: &Taken) -> bool {
    if let Some(error) = &taken.failed {
        marks::sound_ended_early(&place.role, error);
    }
    let recording = Recording::open(place.captures.store(), taken.run).ok();
    let came = recording.and_then(|recording| Some((recording.tracks().all(), recording.span()?)));
    let recorded = came
        .as_ref()
        .map(|(tracks, span)| Recorded { run: taken.run, tracks, clock: taken.clock, span: *span });
    place.add(recorded)
}
