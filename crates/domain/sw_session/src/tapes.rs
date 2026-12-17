//! The tapes of a session: those recorded, and the bench tape the first act opens when nothing records (Q5). Each
//! tape is a run of the session's eventfull store, and a user item of its project once saved ([Tapes::store]); a
//! project opened lists the tapes it stores ([Tapes::stored]), their runs closed.

use crate::buses::BusTracks;
use crate::items::Unsaved;
use crate::record::DeviceTrack;
use crate::tape_error::TapeError;
use crate::who::{Doer, WhoTrack};
use logweaver_marks::Text;
use sw_api_types::{ActViewOwned, ActorId, EntryRef, ItemRef, SessionTime, TAPE_NAME_MAX, TapeId, TimeRange, TrackId};
use sw_capture::eventfull_store::{EventItem, Refused, RunSnapshot, StoreError};
use sw_capture::{ActorDefOwned, Capture, CaptureError, Captures, ClockKey, Recorder, RunPlace, TickSpan};
use ww_api::prelude::MaxLen;

/// Most tapes a session holds at once: as many as `session.tapes` lists.
pub const TAPES_MAX: usize = sw_session_api::TAPES_MAX;

/// How a tape began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeKind {
    /// A recording started it.
    Recording,
    /// An act on hardware while nothing recorded: the tape holds the Who track, and a recording continues on it.
    Bench,
    /// A file opened into the session, such as a sound file ([Tapes::begin_file]); its run is written once and closed.
    File,
}

/// One tape of the session: a run being written, or one written before.
pub struct Tape {
    id: TapeId,
    kind: TapeKind,
    pub(crate) name: MaxLen<String, TAPE_NAME_MAX>,
    /// When it began and ended, on the session's clock.
    start: SessionTime,
    /// Set when its recording stops or its run closes.
    end: Option<SessionTime>,
    /// Where its run sits on the session's clock: a run of an earlier session is shifted by when it was recorded.
    place: RunPlace,
    /// The run's writer while the session writes it.
    pub(crate) capture: Option<Capture>,
    /// Appears with the tape's first act.
    who: Option<WhoTrack>,
    /// The device streams recorded on it.
    pub(crate) devices: Vec<DeviceTrack>,
    /// A track per I2C bus the session made calls on.
    pub(crate) buses: BusTracks,
    /// Writes them, until the recording stops.
    pub(crate) recorder: Option<Recorder>,
    /// The project's item that stores the tape, once stored.
    item: Option<EntryRef>,
    /// The item holds the tape as it is now.
    stored: bool,
}

impl core::fmt::Debug for Tape {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tape")
            .field("id", &self.id())
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("start", &self.start)
            .field("end", &self.end)
            .field("place", &self.place)
            .field("who", &self.who)
            .field("devices", &self.devices.len())
            .finish()
    }
}

impl Tape {
    /// A tape written before, as the project stores it in item `item`, from `start` to `end` on the session's clock,
    /// its run at `place`.
    pub(crate) fn stored(
        (id, kind): (TapeId, TapeKind),
        name: MaxLen<String, TAPE_NAME_MAX>,
        (start, end, place): (SessionTime, Option<SessionTime>, RunPlace),
        who: Option<WhoTrack>,
        item: EntryRef,
    ) -> Self {
        Self {
            id,
            kind,
            name,
            start,
            end,
            place,
            capture: None,
            who,
            devices: Vec::new(),
            buses: BusTracks::default(),
            recorder: None,
            item: Some(item),
            stored: true,
        }
    }

    /// A tape of a file, whose run `id` on the session's `clock` closed, from `start` to `end`; not stored yet.
    pub(crate) fn file(
        (id, clock): (TapeId, ClockKey),
        name: MaxLen<String, TAPE_NAME_MAX>,
        (start, end): (SessionTime, SessionTime),
    ) -> Self {
        Self {
            id,
            kind: TapeKind::File,
            name,
            start,
            end: Some(end),
            place: RunPlace::own(clock),
            capture: None,
            who: None,
            devices: Vec::new(),
            buses: BusTracks::default(),
            recorder: None,
            item: None,
            stored: false,
        }
    }

    /// The tape's id: its run's.
    pub fn id(&self) -> TapeId {
        self.id
    }

    /// How it began.
    pub fn kind(&self) -> TapeKind {
        self.kind
    }

    /// Its name: "tape-2", or the one [Tapes::rename] gave.
    pub fn name(&self) -> &MaxLen<String, TAPE_NAME_MAX> {
        &self.name
    }

    /// When it began: its recording's start, or its first act's.
    pub fn start(&self) -> SessionTime {
        self.start
    }

    /// When its recording stopped; `None` while it is written.
    pub fn end(&self) -> Option<SessionTime> {
        self.end
    }

    /// Where its run sits on the session's clock.
    pub fn place(&self) -> RunPlace {
        self.place
    }

    /// Its Who track, once it has an act.
    pub fn who(&self) -> Option<&WhoTrack> {
        self.who.as_ref()
    }

    /// The tracks of the device streams recorded on it.
    pub fn devices(&self) -> &[DeviceTrack] {
        &self.devices
    }

    /// Whether the session writes its run: a tape whose run closed, at a save or an open, is not.
    pub fn is_written(&self) -> bool {
        self.capture.is_some()
    }

    /// What is written on it so far, while the session writes its run.
    pub fn snapshot(&self) -> Option<RunSnapshot> {
        self.capture.as_ref().map(Capture::snapshot)
    }

    /// The project's item that stores it, once stored.
    pub(crate) fn item(&self) -> Option<EntryRef> {
        self.item
    }

    /// The acts on its Who track that overlap `range`, of `actor` when given: from the run's writer while it is
    /// written, else from the project.
    fn acts(&self, captures: &Captures, range: TimeRange, actor: Option<ActorId>) -> Vec<ActViewOwned> {
        let Some(who) = &self.who else { return Vec::new() };
        let store = captures.store();
        if let Some(capture) = &self.capture {
            let run = capture.snapshot();
            let read = |track, span: Option<TickSpan>| {
                // late items went to the backfill run, under the same track
                let runs = core::iter::once(&run).chain(run.backfill.as_deref());
                let tracks = runs.filter_map(|run| run.tracks.get(&track));
                tracks.filter_map(|t| t.items(span, store.cache()).ok()).flat_map(|read| read.items).collect()
            };
            return who.acts(&read, (range, self.place.shift), actor);
        }
        // A run that does not read has no acts to show; the tape still lists.
        let Ok(held) = store.read_relations(self.id) else {
            return Vec::new();
        };
        let read = |track, span: Option<TickSpan>| -> Vec<EventItem> {
            let runs = core::iter::once(held.run()).chain(held.backfill());
            let reads = runs.filter_map(|run| run.events.items(track, span).ok());
            reads.flat_map(|read| read.items).collect()
        };
        who.acts(&read, (range, self.place.shift), actor)
    }

    /// The start and end ticks of `item` on the session's clock; `None` when the tape has no such track, or the track
    /// no such item.
    pub(crate) fn item_times(&self, captures: &Captures, item: ItemRef) -> Result<Option<(i64, i64)>, StoreError> {
        let store = captures.store();
        let times = if let Some(capture) = &self.capture {
            let run = capture.snapshot();
            let Some(track) = run.tracks.get(&item.track) else {
                return Ok(None);
            };
            track.reads(store.cache().clone())?.times(item.ordinal)?
        } else {
            match store.read_run(item.run)?.events.event_reads(item.track) {
                Err(StoreError::Refused(Refused::UnknownTrackId { .. })) => return Ok(None),
                reads => reads?.times(item.ordinal)?,
            }
        };
        let shift = self.place.shift.0;
        Ok(times.map(|times| (times.start.saturating_add(shift), times.end.saturating_add(shift))))
    }
}

/// Where an act went: the tape, and the track of its actor's lane on that tape's Who track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActRef {
    /// The tape whose Who track holds the act.
    pub tape: TapeId,
    /// The actor's track on it.
    pub track: TrackId,
}

/// What changed of the tapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TapesMoved {
    /// A tape came or went, or its name or end changed.
    pub tapes: bool,
    /// The recording started or stopped.
    pub recording: bool,
}

/// The tapes of one session, and the one being recorded.
pub struct Tapes {
    captures: Captures,
    /// Nonce of the next tape's run: the session's own, so two sessions in one store never meet.
    next_nonce: u64,
    tapes: Vec<Tape>,
    /// Index into `tapes` of the tape a recording or an act goes to.
    pub(crate) current: Option<usize>,
    /// When the running recording started.
    pub(crate) recording: Option<SessionTime>,
    /// Tapes opened so far, for the next one's name.
    opened: u32,
    /// Actors named in the store.
    named: std::collections::BTreeSet<ActorId>,
    /// What changed since [Tapes::take_moved].
    pub(crate) moved: TapesMoved,
    /// The entries of comments, markers and edits no save has sealed yet.
    pub(crate) unsaved: Option<Unsaved>,
}

impl core::fmt::Debug for Tapes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tapes").field("tapes", &self.tapes).field("current", &self.current).finish()
    }
}

impl Tapes {
    /// No tapes yet; their runs go into `captures`, numbered from the session's `record`.
    pub fn new(captures: Captures, record: [u8; 16]) -> Self {
        let mut first = [0; 8];
        first.copy_from_slice(&record[..8]);
        Tapes {
            captures,
            next_nonce: u64::from_le_bytes(first),
            tapes: Vec::new(),
            current: None,
            recording: None,
            opened: 0,
            named: std::collections::BTreeSet::new(),
            moved: TapesMoved::default(),
            unsaved: None,
        }
    }

    /// The tapes `captures`' project stores, their runs closed; new tapes are numbered from the session's `record`.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] when the project stores more than [TAPES_MAX] tapes.
    pub fn stored(captures: Captures, record: [u8; 16]) -> Result<Self, TapeError> {
        let tapes = crate::stored::load(&captures)?;
        // This session may have written runs of the project already, from the nonces after its record's.
        let used = captures.store().project().state().runs.keys().map(|run| run.nonce).max();
        let mut session = Self::new(captures, record);
        if let Some(used) = used.filter(|used| *used >= session.next_nonce) {
            session.next_nonce = used.wrapping_add(1);
        }
        session.opened = u32::try_from(tapes.len()).expect("at most TAPES_MAX tapes");
        session.tapes = tapes;
        Ok(session)
    }

    /// Puts each tape changed since the last call as its item of the project. Its comments, markers and edits are in
    /// the project already: from here on they count as saved.
    ///
    /// # Errors
    ///
    /// [TapeError] when an item cannot be encoded or the project refuses it; the tapes put before it stay put.
    pub fn store(&mut self) -> Result<(), TapeError> {
        for at in 0..self.tapes.len() {
            let tape = self.tapes.get(at).expect("an index below the length");
            if tape.stored {
                continue;
            }
            let item = crate::stored::put(&self.captures, tape)?;
            let tape = self.tape_mut(at);
            tape.item = Some(item);
            tape.stored = true;
        }
        self.unsaved = None;
        Ok(())
    }

    /// Whether a tape changed, or a comment or marker was edited, since [Self::store].
    pub fn unstored(&self) -> bool {
        self.unsaved.is_some() || self.tapes.iter().any(|tape| !tape.stored)
    }

    /// Closes the run of every tape still written, ending it at `now`; the next act opens a new bench tape.
    ///
    /// # Errors
    ///
    /// [TapeError::Recording] while a recording runs, nothing closed. [TapeError::Capture] when a run cannot be
    /// closed: the runs before it are.
    pub fn close_runs(&mut self, now: SessionTime) -> Result<(), TapeError> {
        if self.recording.is_some() {
            return Err(TapeError::Recording);
        }
        self.current = None;
        for tape in &mut self.tapes {
            let Some(capture) = tape.capture.take() else { continue };
            // The store ends a run only once its lanes' writers are gone.
            if let Some(who) = &mut tape.who {
                who.close();
            }
            tape.buses.close();
            if tape.end.is_none() {
                tape.end = Some(now);
                tape.stored = false;
                self.moved.tapes = true;
            }
            capture.close().map_err(TapeError::Capture)?;
        }
        Ok(())
    }

    /// The store the tapes are written to.
    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    /// What changed since the last call.
    pub fn take_moved(&mut self) -> TapesMoved {
        std::mem::take(&mut self.moved)
    }

    /// Stops the recording at `now` and gives its tape; the next act opens a bench tape. `None` when nothing
    /// records. An item that arrives later is not written.
    pub fn stop_recording(&mut self, now: SessionTime) -> Option<&Tape> {
        self.recording.take()?;
        let at = self.current.take().expect("a recording has its tape");
        self.moved = TapesMoved { tapes: true, recording: true };
        let tape = self.tape_mut(at);
        tape.end = Some(now);
        tape.stored = false;
        tape.recorder = None;
        if let Some(Err(error)) = tape.capture.as_ref().map(Capture::seal) {
            not_sealed(&error);
        }
        Some(tape)
    }

    /// The tape a recording runs on, and when the recording started.
    pub fn recording(&self) -> Option<(TapeId, SessionTime)> {
        let since = self.recording?;
        let at = self.current.expect("a recording has its tape");
        Some((self.tapes.get(at).expect("the current tape is in the list").id(), since))
    }

    /// Names `tape` `name`.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a tape not in the session.
    pub fn rename(&mut self, tape: TapeId, name: MaxLen<String, TAPE_NAME_MAX>) -> Result<(), TapeError> {
        let at = self.position(tape)?;
        let tape = self.tape_mut(at);
        let renamed = tape.name != name;
        tape.name = name;
        tape.stored &= !renamed;
        self.moved.tapes |= renamed;
        Ok(())
    }

    /// Removes `tape` from the session: its run ends and is hidden in the store, its item goes from the project, and
    /// a recording on it stops. Its bytes stay in the store until the project is compacted.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a tape not in the session. [TapeError::Capture] when the store cannot end or hide
    /// the run or delete the item: the tape has left the session all the same.
    pub fn remove(&mut self, tape: TapeId) -> Result<(), TapeError> {
        let at = self.position(tape)?;
        let removed = self.tapes.remove(at);
        self.moved.tapes = true;
        self.current = match self.current {
            Some(current) if current == at => {
                self.moved.recording |= self.recording.take().is_some();
                None
            }
            Some(current) if current > at => Some(current - 1),
            current => current,
        };
        // The store ends a run only once its lanes' writers are gone.
        drop((removed.who, removed.buses, removed.recorder));
        if let Some(capture) = removed.capture {
            capture.abort("the tape was removed").map_err(TapeError::Capture)?;
        }
        self.captures.unshow(tape).map_err(TapeError::Capture)?;
        self.captures.store().delete_run(tape).map_err(|e| TapeError::Capture(e.into()))?;
        match removed.item {
            Some(item) => crate::stored::delete(&self.captures, item).map_err(TapeError::Capture),
            None => Ok(()),
        }
    }

    /// Writes `act` of `doer` on the current tape's Who track, opening a bench tape when there is none.
    ///
    /// # Errors
    ///
    /// [TapeError] when a bench tape cannot be opened or the act cannot be written.
    pub fn record_act(&mut self, act: &ActViewOwned, doer: Doer<'_>) -> Result<ActRef, TapeError> {
        let _write = logweaver_marks::span!(
            "tape.record_act",
            path: str = Text::format(format_args!("{}", act.path.as_str())).as_str()
        );
        let at = match self.current {
            Some(at) => at,
            None => self.open(TapeKind::Bench, act.span.start)?,
        };
        let tape = self.tapes.get_mut(at).expect("the current tape is in the list");
        let capture = tape.capture.as_mut().expect("the current tape's run is written");
        let added = tape.who.get_or_insert_with(WhoTrack::default).push(capture, act, doer).map_err(TapeError::Who)?;
        let tape_id = tape.id();
        let track = tape.who.as_ref().and_then(|who| who.lane(act.actor)).expect("the act's lane was added");
        if added {
            self.name_actor(act.actor, doer);
        }
        Ok(ActRef { tape: tape_id, track })
    }

    /// Names `actor` in the store, once.
    pub(crate) fn name_actor(&mut self, actor: ActorId, doer: Doer<'_>) {
        if self.named.insert(actor) {
            let def = ActorDefOwned { id: actor, name: doer.name.into(), kind: doer.kind };
            // An unnamed actor still has its lane and its entries; they then show its id.
            if self.captures.define_actor(def).is_err() {
                self.named.remove(&actor);
            }
        }
    }

    /// The acts of every tape that overlap `range`, of `actor` when given, the first `limit` of them by start.
    pub fn acts(&self, range: TimeRange, actor: Option<ActorId>, limit: usize) -> Vec<ActViewOwned> {
        let mut acts = Vec::new();
        for tape in &self.tapes {
            acts.extend(tape.acts(&self.captures, range, actor));
            if acts.len() >= limit {
                break;
            }
        }
        acts.truncate(limit);
        acts
    }

    /// The tapes, oldest first.
    pub fn list(&self) -> &[Tape] {
        &self.tapes
    }

    pub(crate) fn tape_mut(&mut self, at: usize) -> &mut Tape {
        self.tapes.get_mut(at).expect("the current tape is in the list")
    }

    fn position(&self, tape: TapeId) -> Result<usize, TapeError> {
        self.tapes.iter().position(|t| t.id() == tape).ok_or(TapeError::Unknown)
    }

    /// A nonce for a run of the session that is no tape, such as a spectrogram's (TL-10): no other run of the session
    /// takes it.
    pub fn take_nonce(&mut self) -> u64 {
        let nonce = self.next_nonce;
        self.next_nonce = self.next_nonce.wrapping_add(1);
        nonce
    }

    /// Begins a new run in the store, for a tape.
    pub(crate) fn begin_run(&mut self) -> Result<Capture, TapeError> {
        let capture = self.captures.begin(self.next_nonce).map_err(TapeError::Capture)?;
        self.next_nonce = self.next_nonce.wrapping_add(1);
        Ok(capture)
    }

    /// Adds `tape`, whose run is closed, as the newest.
    pub(crate) fn push_closed(&mut self, tape: Tape) {
        self.tapes.push(tape);
        self.moved.tapes = true;
    }

    pub(crate) fn open(&mut self, kind: TapeKind, start: SessionTime) -> Result<usize, TapeError> {
        if self.tapes.len() >= TAPES_MAX {
            return Err(TapeError::TooMany { max: TAPES_MAX });
        }
        let capture = self.begin_run()?;
        self.opened += 1;
        let name = MaxLen::new(format!("tape-{}", self.opened)).expect("tape-N is shorter than TAPE_NAME_MAX");
        let id = capture.id();
        let tape = Tape {
            id,
            kind,
            name,
            start,
            end: None,
            place: RunPlace::own(self.captures.clock().key()),
            capture: Some(capture),
            who: None,
            devices: Vec::new(),
            buses: BusTracks::default(),
            recorder: None,
            item: None,
            stored: false,
        };
        self.tapes.push(tape);
        self.moved.tapes = true;
        let at = self.tapes.len() - 1;
        self.current = Some(at);
        Ok(at)
    }
}

/// The items of a stopped tape stay readable from memory, yet have no lasting place, because of `error`.
fn not_sealed(error: &CaptureError) {
    logweaver_marks::warn!(
        name: "tape.not_sealed",
        "a stopped tape is not sealed: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{act, all, at, doer, name, start};

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    #[test]
    fn the_first_act_opens_a_bench_tape_and_recording_continues_on_it() {
        let mut tapes = tapes();
        let first = tapes.record_act(&act(1, 10), doer("one")).expect("a bench tape opens");
        assert_eq!(tapes.list().len(), 1);
        assert_eq!(tapes.list()[0].kind(), TapeKind::Bench);
        assert_eq!(start(&mut tapes, at(15)).expect("recording"), first.tape, "recording continues on the bench tape");
        let second = tapes.record_act(&act(2, 20), doer("two")).expect("on the same tape");
        assert_eq!(second.tape, first.tape);
        assert_ne!(second.track, first.track, "each actor has a lane of its own");
        assert!(tapes.stop_recording(at(25)).is_some());
        let third = tapes.record_act(&act(1, 30), doer("one")).expect("a new bench tape");
        assert_ne!(third.tape, first.tape);
        assert_eq!(tapes.acts(all(), Some(ActorId(1)), 10).len(), 2);
        assert_eq!(tapes.acts(all(), None, 2).len(), 2, "the limit holds across tapes");
    }

    #[test]
    fn a_recording_tape_has_no_who_track_until_its_first_act() {
        let mut tapes = tapes();
        start(&mut tapes, at(5)).expect("a tape");
        assert!(tapes.list()[0].who().is_none());
        tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
        assert_eq!(tapes.list()[0].who().map(WhoTrack::len), Some(1));
    }

    #[test]
    fn acts_read_back_from_the_store_in_order_of_start_within_the_range() {
        let mut tapes = tapes();
        // answered out of order: the later call's answer came first
        for (actor, at) in [(1, 30), (2, 20), (1, 10), (2, 40)] {
            tapes.record_act(&act(actor, at), doer(if actor == 1 { "one" } else { "two" })).expect("recorded");
        }
        let starts = |acts: Vec<ActViewOwned>| acts.iter().map(|act| act.span.start.raw()).collect::<Vec<_>>();
        assert_eq!(starts(tapes.acts(all(), None, 10)), [10, 20, 30, 40]);
        let middle = TimeRange { start: at(15), end: at(31) };
        assert_eq!(starts(tapes.acts(middle, None, 10)), [20, 30]);
        assert_eq!(starts(tapes.acts(all(), Some(ActorId(2)), 10)), [20, 40]);
        assert_eq!(tapes.acts(all(), None, 10)[0], act(1, 10), "the act reads back whole");
    }

    #[test]
    fn an_act_is_stored_as_the_items_type_on_its_stable_wire_line_and_reads_back() {
        use sw_api_types::eventfull_core::ItemsOwned;
        use sw_items::act::{ACT_PATH, WHO_LABEL};

        let mut tapes = tapes();
        tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
        let run = tapes.tapes[0].id();
        let described = tapes.captures.store().described(run).expect("the run is described");
        let who = described.tracks.values().find(|def| def.label == WHO_LABEL).expect("the Who track is described");
        let ItemsOwned::ShrinkWrap(ty) = &who.items else {
            panic!("the Who track holds typed items: {:?}", who.items)
        };
        assert_eq!(ty.path, ACT_PATH);
        assert_eq!(ty.krate, sw_items::ITEMS_VERSION.make_owned(), "the crate is named with its own version");
        assert_eq!(ty.wire, Some(sw_items::WIRE), "the track states the items' wire line");
        assert!(!sw_items::WIRE.is_design_line(), "a stored type is on a stable line");
        assert_eq!(tapes.acts(all(), None, 10), [act(1, 10)], "the act reads back whole");
    }

    #[test]
    fn a_tape_is_named_in_order_and_spans_its_recording() {
        let mut tapes = tapes();
        tapes.record_act(&act(1, 10), doer("one")).expect("a bench tape");
        start(&mut tapes, at(20)).expect("recording");
        assert_eq!(tapes.recording().map(|(_, since)| since), Some(at(20)), "the recording starts at its own time");
        let stopped = tapes.stop_recording(at(30)).expect("it recorded");
        assert_eq!((stopped.name().as_str(), stopped.start(), stopped.end()), ("tape-1", at(10), Some(at(30))));
        assert!(tapes.stop_recording(at(40)).is_none(), "nothing records any more");
        let second = start(&mut tapes, at(50)).expect("a new tape");
        tapes.rename(second, name("plug test")).expect("a tape of the session");
        let names: Vec<&str> = tapes.list().iter().map(|tape| tape.name().as_str()).collect();
        assert_eq!(names, ["tape-1", "plug test"]);
    }

    #[test]
    fn a_removed_tape_leaves_the_session_and_its_acts_go_with_it() {
        let mut tapes = tapes();
        let first = tapes.record_act(&act(1, 10), doer("one")).expect("a bench tape").tape;
        start(&mut tapes, at(20)).expect("recording");
        tapes.remove(first).expect("removed");
        assert!(tapes.list().is_empty());
        assert!(tapes.recording().is_none(), "the recording on it stopped");
        assert!(tapes.acts(all(), None, 10).is_empty());
        assert!(matches!(tapes.remove(first), Err(TapeError::Unknown)));
        let next = tapes.record_act(&act(1, 30), doer("one")).expect("a new bench tape");
        assert_ne!(next.tape, first);
        assert_eq!(tapes.list()[0].name().as_str(), "tape-2", "a name is not given twice");
    }

    #[test]
    fn each_actor_is_named_in_the_store_once() {
        let mut tapes = tapes();
        tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
        tapes.record_act(&act(1, 20), doer("one")).expect("recorded");
        let state = tapes.captures().store().project().state();
        let names: Vec<&str> = state.actors.values().map(|actor| actor.name.as_str()).collect();
        assert_eq!(names, ["one"]);
    }
}
