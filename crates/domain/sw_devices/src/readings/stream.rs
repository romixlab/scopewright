//! The readings of a device's stream or property (REC-15): its value with its unit, or the items that came.
//!
//! A stream is opened once for all who read it. No task runs for it: each reader that is polled takes what the device
//! sent for all of them, and the last one that leaves closes the stream. A recording passes its own items on through
//! a [StreamTap]; the readings then close theirs, so the device streams once.

mod sums;

use self::sums::{Number, Numbers, Sums};
use super::{InputReadings, ReadingsError};
use crate::locked;
use crate::streams::{DeviceStream, Feed};
use core::future::poll_fn;
use core::mem;
use core::task::{Context, Poll, Waker};
use futures_lite::{Stream, stream};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::task::Wake;
use sw_api::sw_api_types::{SessionSpan, SessionTime, SourceRefOwned};
use sw_api::sw_session_api::{
    ChannelReadingOwned, InputFormat, InputInfoOwned, InputScaleOwned, InputState, READING_MAX, READING_MIN, SourceReadingOwned, WhenBack,
};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream, item_stream};
use wire_weaver::observe::{ObserveMode, ObserveProperty, Observed};
use wire_weaver::stream::{Positioned, Run};
use wire_weaver::ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_si::{Micros, Millis, Nanos};

/// How long a reading holds the highest value.
const HELD: SessionSpan = SessionSpan::new(3_000_000_000);

/// How old a sample may get before the device sends it, as a recording asks.
const SAMPLE_AGE_MAX: Micros<u32> = Micros::new(100_000);

/// Most items taken in one poll, so that a fast device does not hold the thread.
// spirit-level: allow(exact-units-plain-number) a bound on a loop
const ITEMS_AT_ONCE_MAX: usize = 1_024;

/// The session's clock, which times the readings.
pub trait ReadingClock: Send + Sync {
    /// The session time now.
    fn now(&self) -> SessionTime;

    /// A future that is ready once the session time reaches `at`.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;
}

/// What the items of an open stream are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    /// Samples, each worth the same in an average.
    Samples,
    /// A value at each change: it holds until the next one, and counts in an average for as long as it held.
    Changes,
}

/// The readings of one stream or property of a device, shared by all who follow it.
pub struct StreamReadings {
    shared: Arc<Shared>,
}

struct Shared {
    source: SourceRefOwned,
    device: Arc<dyn ByPath>,
    api: Arc<ApiBundleOwned>,
    stream: DeviceStream,
    clock: Arc<dyn ReadingClock>,
    /// How its values are read; `None` for a stream whose items are counted.
    numbers: Option<Numbers>,
    state: Mutex<State>,
    wakers: Arc<Wakers>,
}

/// The tasks of the followers. What the device's stream wakes, wakes them all, as any of them may leave.
#[derive(Default)]
struct Wakers(Mutex<BTreeMap<u64, Waker>>);

impl Wake for Wakers {
    fn wake(self: Arc<Self>) {
        let all: Vec<Waker> = locked(&self.0).values().cloned().collect();
        for waker in all {
            waker.wake();
        }
    }
}

/// The stream as it is now, and what each follower has of it.
struct State {
    feeding: Feeding,
    tally: Tally,
    /// The number of the next follower or tap.
    next: u64,
}

/// Where the items come from.
enum Feeding {
    /// Nothing is open.
    Closed,
    Opening(BoxFuture<'static, Result<Opened, Error>>),
    Open(Items),
    /// A recording runs: its taps pass the items on.
    Recorded {
        taps: u32,
        /// The tap whose items count; those of a second recording are the same ones.
        feeder: Option<u64>,
    },
}

struct Opened {
    items: Items,
    sent: Sent,
}

enum Items {
    Plain(ItemStream<Vec<u8>>),
    Positioned(ItemStream<Positioned<Vec<u8>>>),
    Observed(ItemStream<Observed>),
}

/// What an item of a device's stream says to its readings.
#[derive(Clone, Copy, Debug)]
pub enum Told<'a> {
    /// The bytes of an item as a plain stream gives them: with its time, where the stream is batched with one.
    Entry(&'a [u8]),
    /// The bytes of a value alone.
    Value(&'a [u8]),
    /// The link to the device went down.
    Away,
    /// The link is back.
    Back,
    /// The last item.
    Ended,
    /// Nothing a reading tells.
    Other,
}

/// An item of a stream opened by path.
pub trait StreamItem {
    /// What it says.
    fn told(&self) -> Told<'_>;
}

impl StreamItem for Vec<u8> {
    fn told(&self) -> Told<'_> {
        Told::Entry(self)
    }
}

impl StreamItem for Positioned<Vec<u8>> {
    fn told(&self) -> Told<'_> {
        match self {
            Self::Item { run: Run::Live, value, .. } => Told::Value(value),
            Self::Session(_) => Told::Back,
            Self::Disconnected => Told::Away,
            _ => Told::Other,
        }
    }
}

impl StreamItem for Observed {
    fn told(&self) -> Told<'_> {
        match self {
            Self::Value { value, .. } => Told::Value(value),
            Self::Resumed => Told::Back,
            Self::Disconnected => Told::Away,
            Self::Ended(_) => Told::Ended,
            _ => Told::Other,
        }
    }
}

impl core::fmt::Debug for StreamReadings {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("StreamReadings").field("stream", &self.shared.stream).finish_non_exhaustive()
    }
}

impl StreamReadings {
    /// The readings of `stream` of `device`, whose API is `api`, told as those of `source`. Keep one for each source:
    /// its followers share the stream.
    pub fn new(
        source: SourceRefOwned,
        device: Arc<dyn ByPath>,
        api: Arc<ApiBundleOwned>,
        stream: DeviceStream,
        clock: Arc<dyn ReadingClock>,
    ) -> Self {
        let numbers = Numbers::of(&api, &stream);
        let state = State {
            feeding: Feeding::Closed,
            tally: Tally { followers: BTreeMap::new(), newest: None, sent: Sent::Samples, away: false },
            next: 0,
        };
        let shared = Shared {
            source,
            device,
            api,
            stream,
            clock,
            numbers,
            state: Mutex::new(state),
            wakers: Arc::default(),
        };
        Self { shared: Arc::new(shared) }
    }

    /// Closes the stream the readings opened, as a recording is about to open its own. Until the tap is dropped the
    /// readings come from what passes [StreamTap::through]; after that they open the stream again.
    pub fn recorded(&self) -> StreamTap {
        let mut state = locked(&self.shared.state);
        let id = state.number();
        let before = if let Feeding::Recorded { taps, .. } = &mut state.feeding {
            *taps += 1;
            None
        } else {
            Some(mem::replace(&mut state.feeding, Feeding::Recorded { taps: 1, feeder: None }))
        };
        drop(state);
        // Closing a stream may run the device's code, so it happens without the lock.
        drop(before);
        self.shared.wakers.clone().wake();
        StreamTap { shared: self.shared.clone(), id }
    }
}

impl InputReadings for StreamReadings {
    fn info(&self) -> BoxFuture<'_, Result<InputInfoOwned, ReadingsError>> {
        let shared = &self.shared;
        let listening = !locked(&shared.state).tally.followers.is_empty();
        let info = InputInfoOwned {
            source: shared.source.clone(),
            state: if listening { InputState::Listening } else { InputState::Closed },
            users: MaxLen::new(Vec::new()).expect("empty fits"),
            scale: if shared.numbers.is_some() { InputScaleOwned::Open } else { InputScaleOwned::Items },
            format: None,
            choices: MaxLen::new(Vec::new()).expect("empty fits"),
            second: None,
            when_back: WhenBack::Resume,
            recording: None,
        };
        Box::pin(core::future::ready(Ok(info)))
    }

    fn follow(&self, every: Millis<u32>, _take_over: bool) -> BoxFuture<'_, Result<ItemStream<SourceReadingOwned>, ReadingsError>> {
        if self.shared.stream.blocked.is_some() {
            return Box::pin(core::future::ready(Err(ReadingsError::NotOffered)));
        }
        Box::pin(async move {
            // Made before the first wait: a call dropped while the stream opens leaves nothing open.
            let follower = Follower::join(&self.shared);
            poll_fn(|cx| follower.poll_open(cx)).await.map_err(ReadingsError::Device)?;
            let mut readings = Readings::new(follower, every);
            Ok(item_stream(stream::poll_fn(move |cx| readings.poll_next(cx))))
        })
    }

    fn set_format(&self, _format: InputFormat) -> BoxFuture<'_, Result<(), ReadingsError>> {
        Box::pin(core::future::ready(Err(ReadingsError::NotOffered)))
    }
}

/// A recording's hand on the readings of the stream it records. Dropped with the recording's items.
pub struct StreamTap {
    shared: Arc<Shared>,
    id: u64,
}

impl core::fmt::Debug for StreamTap {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("StreamTap").field("stream", &self.shared.stream.name).finish_non_exhaustive()
    }
}

impl StreamTap {
    /// `items` of the recording as they are; each also counts in the readings.
    pub fn through<T: StreamItem + 'static>(self, mut items: ItemStream<T>, sent: Sent) -> ItemStream<T> {
        item_stream(stream::poll_fn(move |cx| {
            let next = items.as_mut().poll_next(cx);
            match &next {
                Poll::Ready(Some(Ok(item))) => self.pass(item.told(), sent),
                Poll::Ready(None | Some(Err(_))) => self.pass(Told::Away, sent),
                Poll::Pending => {}
            }
            next
        }))
    }

    fn pass(&self, told: Told<'_>, sent: Sent) {
        let shared = &*self.shared;
        let mut state = locked(&shared.state);
        let Feeding::Recorded { feeder, .. } = &mut state.feeding else { return };
        if *feeder.get_or_insert(self.id) != self.id {
            return;
        }
        let now = shared.clock.now();
        state.tally.turn(sent);
        if !state.tally.take(shared, told, now) {
            state.tally.take(shared, Told::Away, now);
        }
    }
}

impl Drop for StreamTap {
    fn drop(&mut self) {
        let mut state = locked(&self.shared.state);
        if let Feeding::Recorded { taps, feeder } = &mut state.feeding {
            *taps -= 1;
            if *feeder == Some(self.id) {
                *feeder = None;
            }
            if *taps == 0 {
                state.feeding = Feeding::Closed;
            }
        }
        drop(state);
        // Who still follows opens the stream again.
        self.shared.wakers.clone().wake();
    }
}

impl State {
    fn number(&mut self) -> u64 {
        let number = self.next;
        self.next += 1;
        number
    }

    /// Opens the stream if nothing is open and takes what came. Whether it is open, or was and ended.
    fn advance(&mut self, shared: &Shared, cx: &mut Context<'_>) -> Result<bool, Error> {
        for _ in 0..ITEMS_AT_ONCE_MAX {
            match &mut self.feeding {
                Feeding::Recorded { .. } => return Ok(true),
                Feeding::Closed => self.feeding = Feeding::Opening(shared.open()),
                Feeding::Opening(opening) => match opening.as_mut().poll(cx) {
                    Poll::Pending => return Ok(false),
                    Poll::Ready(Ok(opened)) => {
                        self.tally.turn(opened.sent);
                        self.tally.away = false;
                        self.feeding = Feeding::Open(opened.items);
                    }
                    Poll::Ready(Err(error)) => {
                        self.feeding = Feeding::Closed;
                        return Err(error);
                    }
                },
                Feeding::Open(items) => match items.poll_take(shared, &mut self.tally, cx) {
                    Poll::Pending => return Ok(true),
                    Poll::Ready(true) => {}
                    Poll::Ready(false) => {
                        self.feeding = Feeding::Closed;
                        self.tally.end();
                        return Ok(true);
                    }
                },
            }
        }
        cx.waker().wake_by_ref();
        Ok(matches!(self.feeding, Feeding::Open(_)))
    }
}

impl Items {
    /// Takes the next item into `tally`; false once there are no more.
    fn poll_take(&mut self, shared: &Shared, tally: &mut Tally, cx: &mut Context<'_>) -> Poll<bool> {
        match self {
            Self::Plain(items) => take_next(items, shared, tally, cx),
            Self::Positioned(items) => take_next(items, shared, tally, cx),
            Self::Observed(items) => take_next(items, shared, tally, cx),
        }
    }
}

fn take_next<T: StreamItem>(items: &mut ItemStream<T>, shared: &Shared, tally: &mut Tally, cx: &mut Context<'_>) -> Poll<bool> {
    items.as_mut().poll_next(cx).map(|next| match next {
        Some(Ok(item)) => tally.take(shared, item.told(), shared.clock.now()),
        Some(Err(_)) | None => false,
    })
}

impl Shared {
    /// Opens the stream as a recording does. The call is this process's own: the stream serves every follower.
    fn open(&self) -> BoxFuture<'static, Result<Opened, Error>> {
        let (device, stream) = (self.device.clone(), self.stream.clone());
        Box::pin(async move {
            let cx = CallContext::local();
            if let Feed::Property { batched } = stream.feed {
                return observe(&*device, &cx, &stream.path, batched).await;
            }
            let items = match device.request(&cx, &stream.path, PathOp::Open(stream.arguments)).await? {
                PathAnswer::Positioned { items, .. } => Items::Positioned(items),
                opened => Items::Plain(opened.into_stream()?),
            };
            Ok(Opened { items, sent: Sent::Samples })
        })
    }
}

/// Observes the property at `path`: every sample of a `batched` one where the device gives them, else its changes.
async fn observe(device: &dyn ByPath, cx: &CallContext, path: &[u32], batched: bool) -> Result<Opened, Error> {
    let Some((&index, level)) = path.split_last() else {
        return Err(Error::internal("a property's path names it"));
    };
    let samples = ObserveMode::Samples { every: Micros::new(0), max_age: SAMPLE_AGE_MAX };
    let changes = ObserveMode::OnChange { min: Micros::new(0) };
    let modes: &[ObserveMode] = if batched { &[samples, changes] } else { &[changes] };
    let mut refused = None;
    for &mode in modes {
        let asked = PathOp::Observe(vec![ObserveProperty { index, mode }]);
        let observation = device.request(cx, level, asked).await?.into_observation()?;
        if let Some(granted) = observation.granted.first() {
            let sampled = matches!(granted.mode, ObserveMode::Samples { .. });
            return Ok(Opened {
                items: Items::Observed(observation.updates),
                sent: if sampled { Sent::Samples } else { Sent::Changes },
            });
        }
        refused = observation.refused.first().map(|refused| refused.reason);
    }
    Err(Error::internal(format!("the device does not let the property be observed: {refused:?}")))
}

/// One who follows the stream; the last one dropped closes it.
struct Follower {
    shared: Arc<Shared>,
    id: u64,
}

impl Follower {
    fn join(shared: &Arc<Shared>) -> Self {
        let now = shared.clock.now();
        let mut state = locked(&shared.state);
        let id = state.number();
        let sums = Sums::new(now, state.tally.newest_numbers(shared));
        state.tally.followers.insert(id, sums);
        drop(state);
        Self { shared: shared.clone(), id }
    }

    /// Ready once the stream is open, or with why it does not open.
    fn poll_open(&self, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        match self.advance(cx) {
            Ok(true) => {
                let now = self.shared.clock.now();
                self.with(|sums| sums.since = now);
                Poll::Ready(Ok(()))
            }
            Ok(false) => Poll::Pending,
            Err(error) => Poll::Ready(Err(error)),
        }
    }

    /// Takes what the device sent, for every follower.
    fn advance(&self, cx: &mut Context<'_>) -> Result<bool, Error> {
        let shared = &*self.shared;
        locked(&shared.wakers.0).insert(self.id, cx.waker().clone());
        let waker = Waker::from(shared.wakers.clone());
        let mut state = locked(&shared.state);
        if state.tally.followers.get(&self.id).is_none_or(|sums| sums.ended) {
            return Ok(true);
        }
        let advanced = state.advance(shared, &mut Context::from_waker(&waker));
        drop(state);
        if advanced.is_err() {
            // Each of the others asks the device itself, and has its answer.
            waker.wake();
        }
        advanced
    }

    fn with<T>(&self, act: impl FnOnce(&mut Sums) -> T) -> T {
        let mut state = locked(&self.shared.state);
        act(state.tally.followers.get_mut(&self.id).expect("a follower has its sums until it is dropped"))
    }

    /// What came since the reading before, up to `now`.
    fn reading(&self, now: SessionTime) -> SourceReadingOwned {
        let shared = &*self.shared;
        let mut state = locked(&shared.state);
        let (sent, away) = (state.tally.sent, state.tally.away);
        let sums = state.tally.followers.get_mut(&self.id).expect("a follower has its sums until it is dropped");
        let over = span(sums.since, now);
        let channels = sums.take(shared.numbers.is_some(), sent, now);
        drop(state);
        if away { shared.absent(now, over) } else { shared.reading(InputState::Listening, (now, over), channels) }
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        locked(&self.shared.wakers.0).remove(&self.id);
        let mut state = locked(&self.shared.state);
        state.tally.followers.remove(&self.id);
        let own = matches!(state.feeding, Feeding::Opening(_) | Feeding::Open(_));
        let last = own && state.tally.followers.values().all(|sums| sums.ended);
        let before = last.then(|| {
            state.tally.newest = None;
            mem::replace(&mut state.feeding, Feeding::Closed)
        });
        drop(state);
        drop(before);
    }
}

impl Shared {
    fn reading(&self, state: InputState, (at, over): (SessionTime, SessionSpan), channels: Vec<ChannelReadingOwned>) -> SourceReadingOwned {
        SourceReadingOwned {
            source: self.source.clone(),
            state,
            at,
            over,
            channels: MaxLen::new(channels).expect("a stream of more numbers than a reading tells is counted by its items"),
            recording: None,
        }
    }

    fn absent(&self, at: SessionTime, over: SessionSpan) -> SourceReadingOwned {
        self.reading(InputState::Absent, (at, over), Vec::new())
    }
}

/// The readings one follower gets, on a grid of its own.
struct Readings {
    follower: Follower,
    every: SessionSpan,
    due: SessionTime,
    sleep: BoxFuture<'static, ()>,
    /// The device's going was told: nothing follows.
    over: bool,
}

impl Readings {
    fn new(follower: Follower, every: Millis<u32>) -> Self {
        let millis = every.get().clamp(READING_MIN.get(), READING_MAX.get());
        let every = SessionSpan::new(i64::from(millis) * 1_000_000);
        let clock = &follower.shared.clock;
        let due = after(clock.now(), every);
        let sleep = clock.sleep_until(due);
        Self { follower, every, due, sleep, over: false }
    }

    fn poll_next(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<SourceReadingOwned, Error>>> {
        if self.over {
            return Poll::Ready(None);
        }
        let failed = self.follower.advance(cx).is_err();
        let (ended, came) = self.follower.with(|sums| {
            sums.ended |= failed;
            (sums.ended, sums.came)
        });
        if !ended && self.sleep.as_mut().poll(cx).is_pending() {
            return Poll::Pending;
        }
        let now = self.follower.shared.clock.now();
        if ended && !came {
            self.over = true;
            let since = self.follower.with(|sums| sums.since);
            return Poll::Ready(Some(Ok(self.follower.shared.absent(now, span(since, now)))));
        }
        self.due = after(self.due, self.every);
        if self.due <= now {
            // A reader that was late gets one reading of all that time, not one for each it missed.
            self.due = after(now, self.every);
        }
        self.sleep = self.follower.shared.clock.sleep_until(self.due);
        Poll::Ready(Some(Ok(self.follower.reading(now))))
    }
}

/// What each follower has, and the newest value, which one who comes later starts from.
struct Tally {
    followers: BTreeMap<u64, Sums>,
    newest: Option<Newest>,
    sent: Sent,
    /// The link to the device is down.
    away: bool,
}

/// The bytes of the newest value of a stream of numbers.
struct Newest {
    bytes: Vec<u8>,
    entry: bool,
}

impl Tally {
    /// The items are `sent` from now on: averages begin anew where that changes.
    fn turn(&mut self, sent: Sent) {
        if self.sent != sent {
            self.sent = sent;
            self.followers.values_mut().for_each(Sums::restart);
        }
    }

    /// Takes one item at `now`; false when it says that the stream ended.
    fn take(&mut self, shared: &Shared, told: Told<'_>, now: SessionTime) -> bool {
        let (bytes, entry) = match told {
            Told::Entry(bytes) => (bytes, true),
            Told::Value(bytes) => (bytes, false),
            Told::Away => {
                self.away = true;
                self.newest = None;
                self.followers.values_mut().for_each(Sums::forget);
                return true;
            }
            Told::Back => {
                self.away = false;
                return true;
            }
            Told::Ended => return false,
            Told::Other => return true,
        };
        self.away = false;
        let Some(numbers) = &shared.numbers else {
            self.followers.values_mut().for_each(Sums::count);
            return true;
        };
        let newest = self.newest.get_or_insert_with(|| Newest { bytes: Vec::new(), entry });
        newest.entry = entry;
        newest.bytes.clear();
        newest.bytes.extend_from_slice(bytes);
        if !self.followers.is_empty() {
            let values = numbers.read(&shared.api, bytes, entry);
            let sent = self.sent;
            self.followers.values_mut().for_each(|sums| sums.add(&values, sent, now));
        }
        true
    }

    fn newest_numbers(&self, shared: &Shared) -> Vec<Option<Number>> {
        match (&self.newest, &shared.numbers) {
            (Some(newest), Some(numbers)) => numbers.read(&shared.api, &newest.bytes, newest.entry),
            _ => Vec::new(),
        }
    }

    /// The stream ended for all who follow it now; one who comes later opens it again.
    fn end(&mut self) {
        self.newest = None;
        self.followers.values_mut().for_each(|sums| sums.ended = true);
    }
}
EOF
cat > crates/domain/sw_devices/src/readings/stream/sums.rs <<'EOF'

/// `span` after `at`.
fn after(at: SessionTime, span: SessionSpan) -> SessionTime {
    SessionTime::new(Nanos::new(at.raw().saturating_add(span.get())))
}

/// The time from `from` to `to`; none where the clock went back.
fn span(from: SessionTime, to: SessionTime) -> SessionSpan {
    SessionSpan::new(to.raw().saturating_sub(from.raw()).max(0))
}
