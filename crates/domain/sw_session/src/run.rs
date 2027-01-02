//! One run of a tape: a recording, the acts of a bench, a file opened. Each is a run of the session's eventfull store,
//! written while the session holds its writer and closed after.

use crate::buses::BusTracks;
use crate::made::{ITEM_HEAD_BYTES, MadeTracks};
use crate::who::WhoTrack;
use sw_api_types::{ActViewOwned, ActorId, ItemRef, RunId, SessionTime, TimeRange, TrackId};
use sw_capture::eventfull_store::{EventItem, OpenSeries, RunSnapshot, StoreError};
use sw_capture::{Capture, CaptureError, Captures, ClockKey, FactRef, RunWithLate, Tick, TickSpan};
use sw_device_capture::{DeviceSource, Recorder};
use sw_items::tape::{FILE_NAME_MAX, FileDate, OwnDate};
use sw_session_clock::RunPlace;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// How a run began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// A recording started it.
    Recording,
    /// An act on hardware while nothing recorded: the run holds the Who track, and a recording continues on it.
    Bench,
    /// A file opened into the session, such as a sound file ([Tapes::begin_file](crate::Tapes::begin_file)); written
    /// once and closed.
    File,
}

/// The track of a device stream on a run.
#[derive(Clone, Debug)]
pub struct DeviceTrack {
    /// The track.
    pub id: TrackId,
    /// The stream it was recorded from.
    pub source: DeviceSource,
}

/// A device stream the running recording writes: where, and the recorder that writes it until the stream stops.
pub(crate) struct LiveTrack {
    pub(crate) stretch: Stretch,
    pub(crate) recorder: Recorder,
}

/// Where a stream records: its track, since when, and the open put that shows the track from then on while it
/// records; `None` when the store refused that put.
pub(crate) struct Stretch {
    pub(crate) track: TrackId,
    pub(crate) since: SessionTime,
    pub(crate) open: Option<FactRef>,
}

/// Ends the recorders of `live`: an item that arrives later is not written. Gives where each stream recorded.
pub(crate) fn end(live: Vec<LiveTrack>) -> Vec<Stretch> {
    live.into_iter()
        .map(|LiveTrack { stretch, recorder }| {
            drop(recorder);
            stretch
        })
        .collect()
}

/// The bytes `run` holds in chunks not sealed yet, those of its late items too.
fn open_bytes(run: &RunSnapshot) -> u64 {
    let events = run.tracks.values().map(|track| {
        let heads = (track.open.len() as u64).saturating_mul(ITEM_HEAD_BYTES);
        heads.saturating_add(track.open.payload.len() as u64)
    });
    let series = run.series.values().map(OpenSeries::held_bytes);
    let late = run.backfill.as_deref().map(open_bytes);
    events.chain(series).chain(late).fold(0, u64::saturating_add)
}

/// One run of a tape: being written, or written before.
pub struct Run {
    id: RunId,
    kind: RunKind,
    /// When it began, on the session's clock; a closed run of made tracks whose items lie outside it, their start.
    start: SessionTime,
    /// Set when its recording stops or it closes.
    pub(crate) end: Option<SessionTime>,
    /// Where it sits on the session's clock: a run of an earlier session is shifted by when it was recorded.
    place: RunPlace,
    /// Whether `place` is where it was recorded: false for a run that names no clock (PLAT-24).
    placed: bool,
    /// Its writer while the session writes it.
    pub(crate) capture: Option<Capture>,
    /// Appears with its first act.
    pub(crate) who: Option<WhoTrack>,
    /// The device streams recorded on it.
    pub(crate) devices: Vec<DeviceTrack>,
    /// A track per I2C and SPI bus the session made calls on.
    pub(crate) buses: BusTracks,
    /// The device streams the running recording writes, each until it stops.
    pub(crate) live: Vec<LiveTrack>,
    /// The name of the file a run of [RunKind::File] read (FILE-4).
    pub(crate) file: Option<MaxLen<String, FILE_NAME_MAX>>,
    /// What the file says of when it was made, for a run of [RunKind::File] that stands there (FILE-13).
    pub(crate) dated: Option<FileDate>,
    /// When the file says it was made, wherever the run stands now (FILE-13).
    pub(crate) own_date: Option<OwnDate>,
    /// The tracks a caller made and fills (SCR-1).
    pub(crate) made: Option<MadeTracks>,
    /// Where the items of a closed run of made tracks end; the inner `None` for one without items.
    pub(crate) reach: Option<Option<SessionTime>>,
    /// It holds tracks a caller made since the last save. The project may list it already, for a crash; changes discarded
    /// drop it all the same.
    pub(crate) is_new: bool,
}

impl core::fmt::Debug for Run {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Run")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("start", &self.start)
            .field("end", &self.end)
            .field("place", &self.place)
            .field("who", &self.who)
            .field("devices", &self.devices.len())
            .finish_non_exhaustive()
    }
}

impl Run {
    /// A run the session writes through `capture` on its `clock`, from `start`.
    pub(crate) fn written((capture, clock): (Capture, ClockKey), kind: RunKind, start: SessionTime) -> Self {
        Self {
            id: capture.id(),
            kind,
            start,
            end: None,
            place: RunPlace::own(clock),
            placed: true,
            capture: Some(capture),
            who: None,
            devices: Vec::new(),
            buses: BusTracks::default(),
            live: Vec::new(),
            file: None,
            dated: None,
            own_date: None,
            made: None,
            reach: None,
            is_new: false,
        }
    }

    /// A run written before at `place`, closed, from `start` to `end` on the session's clock, with the Who track it
    /// holds.
    pub(crate) fn closed(
        (id, place): (RunId, RunPlace),
        kind: RunKind,
        (start, end): (SessionTime, Option<SessionTime>),
        who: Option<WhoTrack>,
    ) -> Self {
        Self {
            id,
            kind,
            start,
            end,
            place,
            placed: true,
            capture: None,
            who,
            devices: Vec::new(),
            buses: BusTracks::default(),
            live: Vec::new(),
            file: None,
            dated: None,
            own_date: None,
            made: None,
            reach: None,
            is_new: false,
        }
    }

    /// The run, which names no clock: where it was recorded is not known (PLAT-24).
    pub(crate) fn unplaced(mut self) -> Self {
        self.placed = false;
        self
    }

    /// Sets it at `place`, its clock set anew on the session's: its start and end move with it.
    pub(crate) fn replace(&mut self, place: RunPlace) {
        let from = self.place.at;
        let moved = |at: SessionTime| SessionTime::new(Nanos::new(from.carry(Tick(at.raw()), place.at).0));
        self.start = moved(self.start);
        self.end = self.end.map(moved);
        self.reach = self.reach.map(|reach| reach.map(moved));
        self.place = place;
        self.placed = true;
    }

    /// Its id in the store.
    pub fn id(&self) -> RunId {
        self.id
    }

    /// How it began.
    pub fn kind(&self) -> RunKind {
        self.kind
    }

    /// When it began: its recording's start, its first act's, or the file's. A run of made tracks may hold items from
    /// before it: it begins with the first of them (SCR-1).
    pub fn start(&self) -> SessionTime {
        let first = self.made.as_ref().and_then(MadeTracks::span).map(|(first, _)| first);
        first.map_or(self.start, |first| first.min(self.start))
    }

    /// When its writer opened, whatever its items say; of a closed run, as [Self::start].
    pub fn opened(&self) -> SessionTime {
        self.start
    }

    /// Where what it holds ends on the timeline, `None` while it still grows there by itself, as a recording does. A
    /// run of made tracks, open or closed, ends with its last item: a caller may keep it open for long after (SCR-1).
    pub(crate) fn reaches(&self) -> Option<SessionTime> {
        match (&self.made, self.reach) {
            (Some(made), _) => made.span().map(|(_, end)| end),
            (None, Some(reach)) => reach,
            (None, None) => self.end,
        }
    }

    /// Whether it is a run of made tracks without an item: it lies nowhere on the timeline.
    pub(crate) fn is_blank(&self) -> bool {
        (self.made.is_some() || self.reach.is_some()) && self.reaches().is_none()
    }

    /// When its recording stopped or it closed; `None` while it is written.
    pub fn end(&self) -> Option<SessionTime> {
        self.end
    }

    /// The name of the file it read, for a run of [RunKind::File] (FILE-4).
    pub fn file(&self) -> Option<&str> {
        self.file.as_deref().map(String::as_str)
    }

    /// What dates a run of [RunKind::File]: what the file says of when it was made, where the run stands there;
    /// `None` for a file run placed by hand or moved (FILE-13).
    pub fn dated(&self) -> Option<FileDate> {
        self.dated
    }

    /// When the file of a run of [RunKind::File] says it was made, which a move leaves as it is (FILE-13); `None` for a file
    /// without a date and one placed by hand.
    pub fn own_date(&self) -> Option<OwnDate> {
        self.own_date
    }

    /// Dates the run by `dated`, which says that the file was made where the run stands now; `wall_zero` is the UTC of the
    /// session's time 0.
    pub(crate) fn date_by(&mut self, dated: Option<FileDate>, wall_zero: Tick) {
        self.dated = dated;
        let own = dated.zip(self.start_in_utc(wall_zero));
        self.own_date = own.map(|(said, at)| OwnDate { at, said });
    }

    /// Sets the run at `place`, its clock set anew by a move or an undo of one. It is dated only where its file says it was
    /// made; `wall_zero` is the UTC of the session's time 0.
    pub(crate) fn move_to(&mut self, place: RunPlace, wall_zero: Tick) {
        self.replace(place);
        let at = self.start_in_utc(wall_zero);
        self.dated = self.own_date.filter(|own| at == Some(own.at)).map(|own| own.said);
    }

    /// Where it starts in UTC; `None` past the years a clock's ticks reach.
    fn start_in_utc(&self, wall_zero: Tick) -> Option<Nanos<i64>> {
        self.start.raw().checked_add(wall_zero.0).map(Nanos::new)
    }

    /// Where it sits on the session's clock.
    pub fn place(&self) -> RunPlace {
        self.place
    }

    /// Whether [Self::place] is where it was recorded; a run without a track names no clock to tell by (PLAT-24).
    pub(crate) fn is_placed(&self) -> bool {
        self.placed
    }

    /// Its Who track, once it has an act.
    pub fn who(&self) -> Option<&WhoTrack> {
        self.who.as_ref()
    }

    /// The tracks of the device streams recorded on it.
    pub fn devices(&self) -> &[DeviceTrack] {
        &self.devices
    }

    /// The tracks of its I2C and SPI buses.
    pub fn buses(&self) -> &BusTracks {
        &self.buses
    }

    /// The tracks a caller made and fills, for a run of them (SCR-1).
    pub fn made(&self) -> Option<&MadeTracks> {
        self.made.as_ref()
    }

    /// Whether a caller still fills it: a run of made tracks that did not end.
    pub(crate) fn is_filled(&self) -> bool {
        self.made.is_some() && self.capture.is_some()
    }

    /// Whether the session writes it: a run closed, at a save or an open, is not.
    pub fn is_written(&self) -> bool {
        self.capture.is_some()
    }

    /// What is written on it so far, while the session writes it.
    pub fn snapshot(&self) -> Option<RunSnapshot> {
        self.capture.as_ref().map(Capture::snapshot)
    }

    /// The bytes its tracks hold in chunks not sealed yet, before they are packed.
    pub(crate) fn open_bytes(&self) -> u64 {
        self.snapshot().map_or(0, |run| open_bytes(&run))
    }

    /// Ends it at `now` and closes its writer; whether its end was set by this. The store ends a run only once its
    /// lanes' writers are gone. What the run holds in memory only is left to [Captures::finish].
    pub(crate) fn close(&mut self, now: SessionTime) -> Result<bool, CaptureError> {
        let Some(capture) = self.capture.take() else { return Ok(false) };
        if let Some(who) = &mut self.who {
            who.close();
        }
        self.buses.close();
        if let Some(made) = &mut self.made {
            made.close();
        }
        self.live.clear();
        let ended = self.end.is_none();
        self.end.get_or_insert(now);
        self.hold_items();
        capture.end()?;
        Ok(ended)
    }

    /// Lets a run of made tracks, closed now, lie where its items do when one lies outside it: a caller may tell of a
    /// time before its run, or after.
    fn hold_items(&mut self) {
        let Some((first, last)) = self.made.as_ref().and_then(MadeTracks::span) else {
            return;
        };
        if first < self.start || self.end.is_some_and(|end| last > end) {
            (self.start, self.end) = (first, Some(last));
        }
    }

    /// Seals what it holds of the session's own tracks while the session writes it, so that it is in the store's
    /// files while it goes on; a recording's tracks seal as they fill.
    pub(crate) fn seal(&mut self) -> Result<(), CaptureError> {
        let Some(capture) = &self.capture else { return Ok(()) };
        if let Some(who) = &mut self.who {
            who.seal()?;
        }
        self.buses.seal()?;
        if let Some(made) = &mut self.made {
            made.seal()?;
        }
        capture.seal()
    }

    /// Seals what its recorders hold: see [Tapes::seal_recording](crate::Tapes::seal_recording).
    pub(crate) fn seal_recorders(&self) -> Result<(), CaptureError> {
        Ok(self.live.iter().try_for_each(|live| live.recorder.seal())?)
    }

    /// Leaves the store: its writer aborted, its puts withdrawn and the run hidden. Its bytes stay until the project
    /// is compacted.
    pub(crate) fn drop_from(self, captures: &Captures, why: &str) -> Result<(), CaptureError> {
        let id = self.id;
        drop((self.who, self.buses, self.live, self.made));
        if let Some(capture) = self.capture {
            capture.abort(why)?;
        }
        captures.unshow(id)?;
        captures.store().delete_run(id)?;
        Ok(())
    }

    /// The acts on its Who track that overlap `range`, of `actor` when given: from its writer while it is written,
    /// else from the project.
    pub(crate) fn acts(&self, captures: &Captures, range: TimeRange, actor: Option<ActorId>) -> Vec<ActViewOwned> {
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
            return who.acts(&read, (range, self.place.at), actor);
        }
        // A run that does not read has no acts to show; its tape still lists.
        let Ok(held) = store.read_relations(self.id) else {
            return Vec::new();
        };
        let read = |track, span: Option<TickSpan>| -> Vec<EventItem> {
            let runs = core::iter::once(held.run()).chain(held.backfill());
            let reads = runs.filter_map(|run| run.events.items(track, span).ok());
            reads.flat_map(|read| read.items).collect()
        };
        who.acts(&read, (range, self.place.at), actor)
    }

    /// The start and end ticks of `item`, one of this run or one that came late to it, on the session's clock; `None` when the run has no such track, or the track
    /// no such item.
    pub(crate) fn item_times(&self, captures: &Captures, item: ItemRef) -> Result<Option<(i64, i64)>, StoreError> {
        let store = captures.store();
        let run = match &self.capture {
            Some(capture) => RunWithLate::written(store, capture.snapshot()),
            None => RunWithLate::kept(store, self.id)?,
        };
        let times = run.times_of(item)?;
        let on_session = |at: i64| self.place.at.to_session(Tick(at)).0;
        Ok(times.map(|times| (on_session(times.start), on_session(times.end))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::at;
    use sw_capture::ClockPlace;
    use sw_late_testkit::LateTrack;

    #[test]
    fn an_item_that_came_late_has_its_times_by_the_run_that_holds_it() {
        let made = LateTrack::of_texts().close();
        let [(holder, ordinal)] = made.late()[..] else {
            panic!("one item came late")
        };
        let clock = made.captures.place_of(made.run).expect("it reads").expect("it is placed").clock;
        let place = RunPlace { clock, at: ClockPlace::starting_at(Tick(100)) };
        let run = Run::closed((made.run, place), RunKind::Recording, (at(0), Some(at(100))), None);
        let times = |run_id, ordinal| {
            let item = ItemRef { run: run_id, track: made.track, ordinal };
            run.item_times(&made.captures, item).expect("the track reads")
        };
        assert_eq!(times(holder, ordinal), Some((120, 120)));
        assert_eq!(times(made.run, 1), Some((130, 130)), "the second of its own");
        assert_eq!(times(holder, ordinal + 1), None);
    }
}
