//! The recorder: one future that writes the items of every open stream on their tracks, until the recording stops.
//!
//! The future holds the streams; the tracks' writers sit in slots it shares with [Recorder], so a stop takes them out
//! at once, whatever the future's thread does: an item that comes later finds an empty slot and is dropped.
//!
//! A counted or reliable stream's items come with their position and the device time of their first unit (the head
//! time): an item stands at that time ([HeadClock]), and a loss the stream reports is a gap on the track up to the next
//! item, as is the change to another session of the device. The values of an observed property stand at their device time
//! where they carry one, else at their arrival; where updates were missed or the link was down, the track has a gap up to the next value. Each entry of a timed
//! batched stream comes with its own time ([TimedEntries]), which places it the same way.
//!
//! [Items::Kept] go on after their stream ended ([kept]): the recorder has them opened again, and the track has a gap up
//! to the first item that comes then. The value of a state track is unknown from the loss on, so a recording stopped
//! while the device is away does not hold the last value to its end. Their device's clock is followed: an item stands where the clock says it was taken,
//! the drift taken out.

mod kept;
mod noted;
#[cfg(test)]
mod tests;

use crate::batched::{Entry, TimedEntries};
use crate::delay::Meter;
use crate::head::HeadClock;
use crate::{CaptureError, DeviceSource, Extent, Tick};
use core::pin::Pin;
use core::task::{Context, Poll};
use eventfull_store::{EventsWriter, ItemRule, Refused, StoreError};
use futures_channel::oneshot;
use kept::Kept;
use logweaver_marks::Text;
use noted::Noted;
use std::sync::{Arc, Mutex};
use sw_clock::{DeviceClock, Stamp};
use wire_weaver::call::{BoxFuture, ItemStream};
use wire_weaver::observe::Observed;
use wire_weaver::stream::{Positioned, Run as Delivered, Session};
use ww_si::units::Item;
use ww_si::{Count, Second};

/// Most items taken from one stream before the others have their turn, and before a stop is seen.
const TURN_ITEMS_MAX: Count<Item, u64> = Count::new(256);

/// The session time now, as a tick of the host clock.
pub type Now = Arc<dyn Fn() -> Tick + Send + Sync>;

/// The future that writes a recording's items; the caller runs it off the UI thread.
pub type RecorderTask = BoxFuture<'static, ()>;

/// The items of a device stream, as the device encodes them.
pub enum Items {
    /// A plain stream's: each item as it arrives.
    Plain(ItemStream<Vec<u8>>),
    /// A counted or reliable stream's: each at its position with its head time, the losses, the changes of session.
    Positioned(ItemStream<Positioned<Vec<u8>>>),
    /// An observed property's: its value now, then its updates.
    Observed {
        /// The values, the losses and the state of the link.
        updates: ItemStream<Observed>,
        /// It gives every sample the device takes, each with its time where the device tells times.
        sampled: bool,
    },
    /// Items that go on after their device was away, on a clock that is followed.
    Kept {
        /// The items until their stream ends.
        items: Box<Items>,
        /// Opens the stream again once its device is back; `None` when it never will.
        again: Box<dyn FnMut() -> BoxFuture<'static, Option<Items>> + Send>,
        /// The device's clock as last read, asked before items are placed; `None` while the device told no time.
        clock: Arc<dyn Fn() -> Option<DeviceClock> + Send + Sync>,
    },
}

/// A device stream opened for a recording.
pub struct OpenStream {
    /// Which stream of which device.
    pub source: DeviceSource,
    /// Its items.
    pub items: Items,
    /// The device's clock, when it was read.
    pub clock: Option<DeviceClock>,
}

impl core::fmt::Debug for OpenStream {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OpenStream")
            .field("role", &self.source.role)
            .field("stream", &self.source.stream.name)
            .finish_non_exhaustive()
    }
}

/// A stream's items and the writer of its track.
pub struct Input {
    /// What the log calls the stream.
    pub name: String,
    /// The items.
    pub items: Items,
    /// The writer of their track.
    pub writer: EventsWriter,
    /// The device's clock, when it was read: it places a stamp, and the head times of a counted stream.
    pub clock: Option<DeviceClock>,
    /// How a plain stream's items are stamped with the device's time; without a stamp and a clock an item stands at
    /// its arrival.
    pub stamp: Option<Stamp>,
    /// Where an item ends, for a track of spans.
    pub extent: Option<Extent>,
    /// How the entries of a timed batched stream split into their time and value; `None` for any other stream.
    pub entries: Option<TimedEntries>,
    /// Measures how far the track is behind its device (REC-26); `None` for one nobody measures.
    pub meter: Option<Meter>,
}

/// One track, until the recording stops.
type Slot = Arc<Mutex<Option<Track>>>;

/// A track being written.
struct Track {
    writer: EventsWriter,
    /// The first value of a sampled property, which came without a time, with its arrival: written once the property
    /// turns out to tell no times, at a loss, or at the stop.
    first: Option<(Tick, Vec<u8>)>,
}

impl Track {
    /// Writes the value held as the first, if one is held.
    fn write_first(&mut self) -> Result<(), StoreError> {
        match self.first.take() {
            Some((arrived, value)) => self.writer.push(arrived, arrived, 0, &value),
            None => Ok(()),
        }
    }

    /// Says that the value of a state track is unknown from `at` on, up to its next one. Any other track has items at
    /// their times alone, so nothing is to say before the next.
    fn unknown_from(&mut self, at: Tick) -> Result<(), StoreError> {
        match self.writer.gap_from(at) {
            Ok(_) | Err(StoreError::Refused(Refused::WrongKind { .. })) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

/// What the values of a property without a time are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Untimed {
    /// Its values, each at its arrival.
    Values,
    /// Not known yet: samples with their times may follow.
    Open,
    /// Repeats of a sample that came with its time.
    Repeats,
}

impl Untimed {
    /// What is known of the values of `items` before the first.
    fn of(items: &Items) -> Self {
        match items {
            Items::Observed { sampled: true, .. } => Self::Open,
            _ => Self::Values,
        }
    }
}

/// A running recording: dropping it ends the recorder's future and gives the writers back to their run.
pub struct Recorder {
    /// The tracks with the names of their streams.
    slots: Vec<(String, Slot)>,
    /// Its end wakes the future.
    _running: oneshot::Sender<()>,
}

impl core::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Recorder").field("tracks", &self.slots.len()).finish_non_exhaustive()
    }
}

impl Recorder {
    /// A recorder of `inputs`, each item placed at the time its device took it where
    /// [Input::stamp] tells, else at the time it arrives, by `now`. Nothing is written before the
    /// future runs.
    pub fn new(inputs: Vec<Input>, now: Now) -> (Self, RecorderTask) {
        let (running, stopped) = oneshot::channel();
        let mut lanes = Vec::with_capacity(inputs.len());
        let mut slots = Vec::with_capacity(inputs.len());
        for Input { name, items, writer, clock, stamp, extent, entries, meter } in inputs {
            let slot: Slot = Arc::new(Mutex::new(Some(Track { writer, first: None })));
            slots.push((name.clone(), slot.clone()));
            let (items, kept) = Kept::split(items);
            lanes.push(Lane {
                name,
                untimed: Untimed::of(&items),
                items,
                kept,
                slot,
                clock,
                stamp,
                head: HeadClock::new(clock),
                extent,
                entries,
                gap: false,
                backfill: Backfill::Done,
                session: None,
                epoch: None,
                noted: Noted::new(meter),
            });
        }
        (Self { slots, _running: running }, Box::pin(Run { lanes, stopped, now }))
    }

    /// Seals what its tracks hold, so that it is in the store's bytes; the recording goes on. A property's first
    /// value whose time is not known yet ([Input::items]) stays held.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when a chunk cannot be written; the tracks before it are sealed.
    pub fn seal(&self) -> Result<(), CaptureError> {
        for (_, slot) in &self.slots {
            if let Some(track) = crate::locked(slot).as_mut() {
                track.writer.seal()?;
            }
        }
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        for (name, slot) in &self.slots {
            let Some(mut track) = crate::locked(slot).take() else { continue };
            if let Err(error) = track.write_first() {
                not_written(name, &error);
            }
        }
    }
}

/// One stream being written on its track.
struct Lane {
    name: String,
    items: Items,
    /// How the lane goes on once its stream ended; `None` for one that ends with it.
    kept: Option<Kept>,
    slot: Slot,
    /// The device's clock, as last read.
    clock: Option<DeviceClock>,
    stamp: Option<Stamp>,
    head: HeadClock,
    extent: Option<Extent>,
    entries: Option<TimedEntries>,
    /// What a property's value without a time is.
    untimed: Untimed,
    /// The live run lost items: the next live item's start ends the gap.
    gap: bool,
    /// Where the backfill run of a resumed stream is.
    backfill: Backfill,
    /// The session of a counted stream, once it told it.
    session: Option<u32>,
    /// The boot number of the device's clock, once an item told it.
    epoch: Option<u32>,
    /// What it notes of its items for the measure of its delay.
    noted: Noted,
}

/// Where the backfill run of a resumed stream is: what the device kept from before the live items, which come first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Backfill {
    /// There is none, or it came whole.
    Done,
    /// It comes, and no live item was written since the resume: a gap up to the next one would lie over its items.
    Awaited,
    /// It comes, behind a live item that was written.
    Behind,
    /// It comes, and its track refused some of it, which the log says.
    Refused,
}

/// What a lane's turn left.
enum Turn {
    /// Nothing more is there yet.
    Waits,
    /// More is there: the other lanes go first.
    Goes,
    /// The stream ended: its device closed it or left.
    Closed,
    /// The lane writes no more: its stream ended for good, or its track takes no more.
    Ends,
}

/// One item of either kind of stream.
enum Taken {
    Plain(Vec<u8>),
    /// An entry of a plain timed batched stream.
    Timed(Entry),
    Positioned(Positioned<Vec<u8>>),
    Observed(Observed),
}

impl Lane {
    /// Writes the items that are there, once the stream is open.
    fn turn(&mut self, cx: &mut Context<'_>, now: &Now) -> Turn {
        match self.opened(cx) {
            Poll::Pending => return Turn::Waits,
            Poll::Ready(false) => return Turn::Ends,
            Poll::Ready(true) => {}
        }
        self.follow_clock();
        let wrote = self.write(cx, now);
        self.noted.turned(self.clock, now);
        match wrote {
            Turn::Closed => self.reopen(now()),
            turn => turn,
        }
    }

    fn write(&mut self, cx: &mut Context<'_>, now: &Now) -> Turn {
        for _ in 0..TURN_ITEMS_MAX.get() {
            let taken = match self.items.poll(cx) {
                Poll::Pending => return Turn::Waits,
                Poll::Ready(None) => {
                    stream_ended(&self.name);
                    return Turn::Closed;
                }
                Poll::Ready(Some(Err(error))) => {
                    stream_failed(&self.name, &error);
                    return Turn::Closed;
                }
                Poll::Ready(Some(Ok(taken))) => taken,
            };
            let Some(taken) = self.split(taken) else {
                not_split(&self.name);
                return Turn::Ends;
            };
            let slot = self.slot.clone();
            let mut slot = crate::locked(&slot);
            let Some(track) = slot.as_mut() else { return Turn::Ends };
            let arrived = now();
            self.noted.arrives();
            let written = match taken {
                Taken::Plain(item) => self.plain(&mut track.writer, &item, arrived),
                Taken::Timed(entry) => self.timed(&mut track.writer, &entry, arrived),
                Taken::Positioned(item) => self.positioned(track, item, arrived),
                Taken::Observed(Observed::Ended(_)) => {
                    stream_ended(&self.name);
                    return Turn::Closed;
                }
                Taken::Observed(update) => self.observed(track, update, arrived),
            };
            if let Err(error) = written {
                not_written(&self.name, &error);
                return Turn::Ends;
            }
        }
        Turn::Goes
    }

    /// Writes an item of a plain stream, at its stamp where it has one.
    fn plain(&mut self, track: &mut EventsWriter, item: &[u8], arrived: Tick) -> Result<(), StoreError> {
        let taken = self.clock.zip(self.stamp).and_then(|(clock, stamp)| clock.place(&stamp, item, arrived));
        self.noted.placed(taken.is_some());
        let at = taken.unwrap_or(arrived);
        let (end, flags) = self.extent.as_ref().and_then(|extent| extent.end(item, None, at)).unwrap_or((at, 0));
        self.mark_gap(track, at);
        track.push(at, end, flags, item)?;
        self.noted.wrote(end, arrived);
        Ok(())
    }

    /// Writes an entry of a timed batched stream, at its own time.
    fn timed(&mut self, track: &mut EventsWriter, entry: &Entry, arrived: Tick) -> Result<(), StoreError> {
        let Entry { t, value } = entry;
        let at = self.head_time(t, arrived).unwrap_or(arrived);
        let (end, flags) = self.extent.as_ref().and_then(|extent| extent.end(value, Some(t), at)).unwrap_or((at, 0));
        self.mark_gap(track, at);
        track.push(at, end, flags, value)?;
        self.noted.wrote(end, arrived);
        Ok(())
    }

    /// `taken` with the entry of a timed batched stream split into its time and value; `None` for an entry that does
    /// not decode.
    fn split(&self, taken: Taken) -> Option<Taken> {
        let Some(entries) = &self.entries else { return Some(taken) };
        match taken {
            Taken::Plain(entry) => entries.split(&entry).map(Taken::Timed),
            Taken::Positioned(item) => {
                let split = item.try_map_timed(|_, entry| entries.split(&entry).map(|Entry { t, value }| (Some(t), value)).ok_or(()));
                split.ok().map(Taken::Positioned)
            }
            Taken::Timed(_) | Taken::Observed(_) => Some(taken),
        }
    }

    /// Where an item stands whose first unit the device took at `head` on the clock of `epoch`, it having arrived at
    /// `arrived`.
    fn start_of(&mut self, head: Option<&Second>, epoch: Option<u32>, arrived: Tick) -> Tick {
        if epoch.is_some() && epoch != self.epoch {
            self.head.restart();
            self.epoch = epoch;
        }
        head.and_then(|head| self.head_time(head, arrived)).unwrap_or(arrived)
    }

    /// The host time of what the device took at `head` and what arrived at `arrived`: the head times count on the
    /// device's clock, so its drift is taken out last.
    fn head_time(&mut self, head: &Second, arrived: Tick) -> Option<Tick> {
        let Some(clock) = self.clock else {
            return self.head.place(head, arrived);
        };
        let at = self.head.place(head, clock.counted(arrived)).map(|at| clock.followed(at));
        self.noted.placed(at.is_some() && self.head.is_on_device());
        at
    }

    /// The stream was lost at `at`: the track has a gap up to its next item.
    fn lost(&mut self, track: &mut Track, at: Tick) {
        self.gap = true;
        // As in mark_gap, a refusal loses only the mark.
        if let Err(error) = track.unknown_from(at) {
            gap_not_marked(&self.name, &error);
        }
    }

    /// Marks the loss the stream told of before the live item at `start`, if it told of one.
    fn mark_gap(&mut self, track: &mut EventsWriter, start: Tick) {
        if !core::mem::take(&mut self.gap) {
            return;
        }
        // A refused gap loses only the mark of the loss: the items go on.
        if let Err(error) = track.gap(start) {
            gap_not_marked(&self.name, &error);
        }
    }

    /// The stream was opened or resumed as `session` says, at `arrived`.
    fn begun(&mut self, track: &mut Track, session: &Session, arrived: Tick) {
        // Positions, and the client's count of the head time, start over in another session.
        let is_other = self.session.is_some_and(|was| was != session.session);
        if is_other || session.ended.is_some() {
            self.head.restart();
        }
        // What the device sent between the two sessions is lost, and no position tells it. A backfill run brings
        // the new session's items from before the live ones: a gap up to the first live item would refuse them.
        let has_backfill = session.resume_from.is_some_and(|from| from < session.live_from);
        if is_other && !has_backfill {
            self.lost(track, arrived);
        }
        self.backfill = if has_backfill { Backfill::Awaited } else { Backfill::Done };
        self.session = Some(session.session);
    }

    /// Marks the loss before the live item at `start`, unless items of a backfill run are still to come that lie there:
    /// the track refuses every item in a gap.
    fn mark_live_gap(&mut self, track: &mut EventsWriter, start: Tick) {
        if self.backfill != Backfill::Awaited {
            return self.mark_gap(track, start);
        }
        self.backfill = Backfill::Behind;
        if core::mem::take(&mut self.gap) {
            gap_over_backfill(&self.name);
        }
    }

    /// `written`, how the track took an item of the backfill run. One that lies in a gap marked before the resume is
    /// lost alone: the track says already that it misses items there.
    fn unless_in_gap(&mut self, written: Result<(), StoreError>) -> Result<(), StoreError> {
        let Err(StoreError::Refused(Refused::BadItem { why: ItemRule::InGap { .. }, .. })) = &written else {
            return written;
        };
        if self.backfill != Backfill::Refused {
            backfill_refused(&self.name);
        }
        self.backfill = Backfill::Refused;
        Ok(())
    }

    /// Writes what a counted or reliable stream gave at `arrived`.
    fn positioned(&mut self, track: &mut Track, item: Positioned<Vec<u8>>, arrived: Tick) -> Result<(), StoreError> {
        match item {
            Positioned::Session(session) => self.begun(track, &session, arrived),
            Positioned::Item { t, clock_epoch, run, value, .. } => {
                let start = self.start_of(t.as_ref(), clock_epoch, arrived);
                let (end, flags) = self.extent.as_ref().and_then(|extent| extent.end(&value, t.as_ref(), start)).unwrap_or((start, 0));
                if run == Delivered::Live {
                    self.mark_live_gap(&mut track.writer, start);
                    track.writer.push(start, end, flags, &value)?;
                    // what a backfill brings is old, not late
                    self.noted.wrote(end, arrived);
                    return Ok(());
                }
                let written = track.writer.push(start, end, flags, &value);
                self.unless_in_gap(written)?;
            }
            Positioned::BackfillDone => self.backfill = Backfill::Done,
            Positioned::Gap { run: Delivered::Live, .. } => self.gap = true,
            // A loss in the backfill run lies before the live items: the track keeps no hole behind them.
            // TODO(TL-4): resume a reopened stream from its cursor, so what the device kept meanwhile fills the gap.
            Positioned::Gap { .. } | Positioned::Disconnected | _ => {}
        }
        Ok(())
    }
}

impl Lane {
    /// Writes the `value` of an observed property that the device took at `t`, if it tells when.
    fn value(&mut self, track: &mut Track, t: Option<&Second>, value: Vec<u8>, arrived: Tick) -> Result<(), StoreError> {
        match (self.untimed, t) {
            (Untimed::Repeats, None) => return Ok(()),
            (Untimed::Open, None) if track.first.is_none() => {
                track.first = Some((arrived, value));
                return Ok(());
            }
            // A second value without a time: the device tells none, so they are all its values.
            (Untimed::Open, None) => {
                self.untimed = Untimed::Values;
                track.write_first()?;
            }
            // The samples begin: the first value was the last sample before them.
            (Untimed::Open, Some(_)) => {
                self.untimed = Untimed::Repeats;
                track.first = None;
            }
            (Untimed::Values, _) | (Untimed::Repeats, Some(_)) => {}
        }
        let start = self.start_of(t, None, arrived);
        self.mark_gap(&mut track.writer, start);
        track.writer.push(start, start, 0, &value)?;
        self.noted.wrote(start, arrived);
        Ok(())
    }

    /// Writes what an observed property gave at `arrived`.
    fn observed(&mut self, track: &mut Track, update: Observed, arrived: Tick) -> Result<(), StoreError> {
        match update {
            Observed::Value { t, value, .. } => self.value(track, t.as_ref(), value, arrived)?,
            Observed::Missed { .. } => {
                track.write_first()?;
                self.gap = true;
            }
            Observed::Disconnected => {
                track.write_first()?;
                self.lost(track, arrived);
            }
            // The device may have restarted: its count of time starts over.
            Observed::Resumed => self.head.restart(),
            // The caller ends the lane at the end; a kind of a later version tells no value.
            Observed::Ended(_) | _ => {}
        }
        Ok(())
    }
}

/// The recorder's future: ready once the recording stopped or every stream ended.
struct Run {
    lanes: Vec<Lane>,
    stopped: oneshot::Receiver<()>,
    now: Now,
}

impl Future for Run {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let run = self.get_mut();
        if Pin::new(&mut run.stopped).poll(cx).is_ready() {
            return Poll::Ready(());
        }
        let now = run.now.clone();
        let mut more = false;
        run.lanes.retain_mut(|lane| match lane.turn(cx, &now) {
            Turn::Waits => true,
            Turn::Goes => {
                more = true;
                true
            }
            Turn::Closed | Turn::Ends => false,
        });
        if run.lanes.is_empty() {
            return Poll::Ready(());
        }
        if more {
            cx.waker().wake_by_ref();
        }
        Poll::Pending
    }
}

/// The stream `name` ended while it was recorded: its device closed it or left.
fn stream_ended(name: &str) {
    logweaver_marks::info!(name: "record.ended", "{stream} ended while it was recorded", stream: str = name);
}

fn stream_failed(name: &str, error: &wire_weaver::call::Error) {
    logweaver_marks::warn!(
        name: "record.failed",
        "{stream} ended while it was recorded: {error}",
        stream: str = name,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

fn gap_not_marked(name: &str, error: &StoreError) {
    logweaver_marks::warn!(
        name: "record.gap",
        "{stream} lost items, which its track could not mark: {error}",
        stream: str = name,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

fn gap_over_backfill(name: &str) {
    logweaver_marks::warn!(
        name: "record.gap_over_backfill",
        "{stream} lost items, which its track may not mark: items the device kept from before are still to come",
        stream: str = name
    );
}

fn backfill_refused(name: &str) {
    logweaver_marks::warn!(
        name: "record.backfill_refused",
        "{stream} was sent items the device kept, which lie in a gap of its track: they are left out",
        stream: str = name
    );
}

fn not_split(name: &str) {
    logweaver_marks::warn!(
        name: "record.not_split",
        "{stream} is recorded no more, an entry of its batches does not decode as the device's API states",
        stream: str = name
    );
}

fn not_written(name: &str, error: &StoreError) {
    logweaver_marks::warn!(
        name: "record.not_written",
        "{stream} is recorded no more, its track refused an item: {error}",
        stream: str = name,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}
