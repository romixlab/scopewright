//! The recorder: one future that writes the items of every open stream on their tracks, until the recording stops.
//!
//! The future holds the streams; the tracks' writers sit in slots it shares with [Recorder], so a stop takes them out
//! at once, whatever the future's thread does: an item that comes later finds an empty slot and is dropped.

use crate::{DeviceSource, Tick};
use core::pin::Pin;
use core::task::{Context, Poll};
use eventfull_store::{EventsWriter, StoreError};
use futures_channel::oneshot;
use logweaver_marks::Text;
use std::sync::{Arc, Mutex};
use sw_clock::{DeviceClock, Stamp};
use wire_weaver::call::{BoxFuture, ItemStream};
use ww_si::Count;
use ww_si::units::Item;

/// Most items taken from one stream before the others have their turn, and before a stop is seen.
const TURN_ITEMS_MAX: Count<Item, u64> = Count::new(256);

/// The session time now, as a tick of the host clock.
pub type Now = Arc<dyn Fn() -> Tick + Send + Sync>;

/// The future that writes a recording's items; the caller runs it off the UI thread.
pub type RecorderTask = BoxFuture<'static, ()>;

/// A device stream opened for a recording.
pub struct OpenStream {
    /// Which stream of which device.
    pub source: DeviceSource,
    /// Its items, as the device encodes them.
    pub items: ItemStream<Vec<u8>>,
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
    pub items: ItemStream<Vec<u8>>,
    /// The writer of their track.
    pub writer: EventsWriter,
    /// What places an item at the time its device took it; without it an item is placed at its arrival.
    pub taken: Option<(DeviceClock, Stamp)>,
}

/// The writer of one track, until the recording stops.
type Slot = Arc<Mutex<Option<EventsWriter>>>;

/// A running recording: dropping it ends the recorder's future and gives the writers back to their run.
pub struct Recorder {
    slots: Vec<Slot>,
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
    /// [Input::taken] tells, else at the time it arrives, by `now`. Nothing is written before the
    /// future runs.
    pub fn new(inputs: Vec<Input>, now: Now) -> (Self, RecorderTask) {
        let (running, stopped) = oneshot::channel();
        let mut lanes = Vec::with_capacity(inputs.len());
        let mut slots = Vec::with_capacity(inputs.len());
        for Input { name, items, writer, taken } in inputs {
            let slot: Slot = Arc::new(Mutex::new(Some(writer)));
            slots.push(slot.clone());
            lanes.push(Lane { name, items, slot, taken });
        }
        (Self { slots, _running: running }, Box::pin(Run { lanes, stopped, now }))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        for slot in &self.slots {
            drop(writer(slot).take());
        }
    }
}

fn writer(slot: &Slot) -> std::sync::MutexGuard<'_, Option<EventsWriter>> {
    slot.lock().expect("a panic while a track was written poisoned its writer")
}

/// One stream being written on its track.
struct Lane {
    name: String,
    items: ItemStream<Vec<u8>>,
    slot: Slot,
    taken: Option<(DeviceClock, Stamp)>,
}

/// What a lane's turn left.
enum Turn {
    /// Nothing more is there yet.
    Waits,
    /// More is there: the other lanes go first.
    Goes,
    /// The stream ended, or its track takes no more.
    Ends,
}

impl Lane {
    fn turn(&mut self, cx: &mut Context<'_>, now: &Now) -> Turn {
        for _ in 0..TURN_ITEMS_MAX.get() {
            let item = match futures_lite::Stream::poll_next(self.items.as_mut(), cx) {
                Poll::Pending => return Turn::Waits,
                Poll::Ready(None) => {
                    stream_ended(&self.name);
                    return Turn::Ends;
                }
                Poll::Ready(Some(Err(error))) => {
                    stream_failed(&self.name, &error);
                    return Turn::Ends;
                }
                Poll::Ready(Some(Ok(item))) => item,
            };
            let mut writer = writer(&self.slot);
            let Some(track) = writer.as_mut() else { return Turn::Ends };
            let arrived = now();
            let taken = self.taken.as_ref().and_then(|(clock, stamp)| clock.place(stamp, &item, arrived));
            let at = taken.unwrap_or(arrived);
            if let Err(error) = track.push(at, at, 0, &item) {
                not_written(&self.name, &error);
                return Turn::Ends;
            }
        }
        Turn::Goes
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
            Turn::Ends => false,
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
// TODO(TL-4): go on recording the stream once its device is back.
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

fn not_written(name: &str, error: &StoreError) {
    logweaver_marks::warn!(
        name: "record.not_written",
        "{stream} is recorded no more, its track refused an item: {error}",
        stream: str = name,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}
