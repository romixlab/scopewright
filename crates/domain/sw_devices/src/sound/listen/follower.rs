//! One follower of an input: a thread that listens and gives a reading each time enough windows went by.

use super::{Input, away, refused};
use crate::readings::ReadingsError;
use core::future::{Future, poll_fn};
use eventfull_audio_in::{AudioInput, ChannelLevel, LevelsOwned, Listener, Mode, Presence, RefusalOwned, SILENCE_DBFS};
use futures_lite::future::or;
use std::sync::Arc;
use sw_api::sw_analyses_api::Db;
use sw_api::sw_session_api::{ChannelReadingOwned, InputState, READING_CHANNELS_MAX, READING_MIN, SourceReadingOwned};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep};
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::shrink_wrap::MaxLen;
use ww_si::exact_units::Rounding;
use ww_si::units::Sample;
use ww_si::{Count, Millis, Nanos};

/// The most readings that wait for a slow reader; past it the thread waits, and the card's meter keeps the newest.
const READINGS_QUEUE_MAX: usize = 4;
/// How often a follower looks whether a card that is held or unplugged can be listened to again.
const LOOK_AGAIN: Nanos<u64> = Nanos::new(500_000_000);

/// Where a follower stands with the card.
enum Stand {
    /// It listens.
    Reads(Listener),
    /// The card is held or unplugged.
    Away(InputState),
}

/// How a stand ended: with the next one, or the refusal that ends the readings; `None` once nobody reads them.
type Next = Option<Result<Stand, RefusalOwned>>;

struct Follower<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    input: Arc<Input<I>>,
    every: Nanos<u64>,
    /// Whether the card is taken from another program: only the first time it is asked. A program that keeps it then
    /// is not asked again and again, and one that has it when it is plugged in later is left alone.
    take_over: bool,
    out: mpsc::Sender<Result<SourceReadingOwned, Error>>,
}

/// Follows `input` with a reading every `every`; answers once the card was asked the first time.
pub(super) async fn start<I>(
    input: Arc<Input<I>>,
    every: Millis<u32>,
    take_over: bool,
) -> Result<ItemStream<SourceReadingOwned>, ReadingsError>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    let internal = |e: std::io::Error| ReadingsError::Device(Error::internal(e));
    let (out, mut readings) = mpsc::channel(READINGS_QUEUE_MAX);
    let (begun, begins) = oneshot::channel();
    let every = every.max(READING_MIN).to_saturating(Rounding::NearestEven);
    let follower = Follower { input, every, take_over, out };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().map_err(internal)?;
    let thread = std::thread::Builder::new().name("sound-listen".to_owned());
    thread.spawn(move || runtime.block_on(follower.run(begun))).map_err(internal)?;
    begins.await.map_err(|e| ReadingsError::Device(Error::internal(e)))?.map_err(refused)?;
    Ok(item_stream(futures_lite::stream::poll_fn(move |cx| readings.poll_recv(cx))))
}

impl<I> Follower<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// Listens, or waits until it can, until nobody reads the readings or the card refuses for good.
    async fn run(mut self, begun: oneshot::Sender<Result<(), RefusalOwned>>) {
        let (first, mut stand) = match self.begin() {
            Ok(stand) => (Ok(()), Some(stand)),
            Err(refusal) => (Err(refusal), None),
        };
        if begun.send(first).is_err() {
            return;
        }
        while let Some(now) = stand {
            let next = match now {
                Stand::Reads(listener) => self.read(listener).await,
                Stand::Away(state) => self.wait(state).await,
            };
            stand = match next {
                Some(Ok(next)) => Some(next),
                Some(Err(refusal)) => {
                    // the last item of the readings; a reader that left meanwhile needs none
                    let _left = self.out.send(Err(Error::unavailable(refusal))).await;
                    None
                }
                None => None,
            };
        }
    }

    /// Listens to the card, or says why it cannot now.
    fn begin(&mut self) -> Result<Stand, RefusalOwned> {
        let take_over = core::mem::take(&mut self.take_over);
        match self.listen(take_over) {
            Ok(Some(listener)) => Ok(Stand::Reads(listener)),
            Ok(None) => Ok(Stand::Away(InputState::Absent)),
            Err(refusal) => away(&refusal).map(Stand::Away).ok_or(refusal),
        }
    }

    /// A listener of the card's stream, at what its next recording takes; `None` for a card that is unplugged. Another
    /// program that uses it loses it only with `take_over`, and never where the system shares the card.
    fn listen(&self, take_over: bool) -> Result<Option<Listener>, RefusalOwned> {
        let card = &self.input.card;
        if card.server.state()?.presence != Presence::Active {
            return Ok(None);
        }
        let endpoint = card.endpoint()?;
        if endpoint.offers(Mode::Shared) {
            return card.server.listen_shared().map(Some);
        }
        let next = card.next()?;
        card.server.listen(next.format, next.period, take_over).map(Some)
    }

    /// Gives the readings of `listener` until its stream ends.
    async fn read(&mut self, mut listener: Listener) -> Next {
        let mut gathered = Gathered::default();
        // how far the readings given run ahead of their times
        let mut ahead = Nanos::<u64>::default();
        let mut heard = false;
        while let Some(live) = self.while_read(poll_fn(|cx| listener.poll_live(cx))).await? {
            if !live.levels.is_some_and(|levels| gathered.add(&levels)) {
                continue;
            }
            heard = true;
            if ahead.saturating_add(gathered.length) < self.every {
                continue;
            }
            ahead = ahead.saturating_add(gathered.length);
            while ahead >= self.every {
                ahead = ahead.saturating_sub(self.every);
            }
            let (channels, over) = gathered.take();
            self.tell(InputState::Listening, channels, over).await?;
        }
        drop(listener);
        if !heard {
            // a card whose streams end at once is not opened again and again
            self.while_read(sleep(LOOK_AGAIN.into())).await?;
        }
        Some(self.begin())
    }

    /// Says that the card is `state`, now and at each reading's time, until that changes.
    async fn wait(&mut self, state: InputState) -> Next {
        let mut told = Instant::now();
        self.tell(state, Vec::new(), Nanos::default()).await?;
        loop {
            let due = self.every.saturating_sub(since(told));
            self.while_read(sleep(due.min(LOOK_AGAIN).into())).await?;
            match self.begin() {
                Ok(Stand::Away(still)) if still == state => {}
                next => return Some(next),
            }
            let over = since(told);
            if over >= self.every {
                told = Instant::now();
                self.tell(state, Vec::new(), over).await?;
            }
        }
    }

    /// Gives a reading taken over the last `over`; `None` once nobody reads them.
    async fn tell(&self, state: InputState, channels: Vec<ChannelReadingOwned>, over: Nanos<u64>) -> Option<()> {
        let reading = SourceReadingOwned {
            source: self.input.source.clone(),
            state,
            at: (self.input.now)(),
            over: over.to_saturating(Rounding::NearestEven),
            channels: MaxLen::new(channels).expect("cut to what a reading holds"),
            recording: None,
        };
        self.out.send(Ok(reading)).await.ok()
    }

    /// What `work` gives; `None` once nobody reads the readings.
    async fn while_read<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let left = async {
            self.out.closed().await;
            None
        };
        or(left, async { Some(work.await) }).await
    }
}

/// How long ago `told` was.
fn since(told: Instant) -> Nanos<u64> {
    told.elapsed().try_into().unwrap_or(Nanos::new(u64::MAX))
}

/// The windows of one reading so far.
#[derive(Default)]
struct Gathered {
    /// The device position of the last window: the meter wakes its listeners for more than a new window.
    at: Option<u64>,
    length: Nanos<u64>,
    /// How many windows it holds, as the mean of their powers is taken over them.
    windows: f64,
    channels: Vec<Channel>,
}

/// A channel over the windows of one reading.
#[derive(Clone, Copy)]
struct Channel {
    peak: f32,
    /// The sum of the windows' powers, 1 at full scale.
    power: f64,
    held: f32,
    /// Samples at full scale in this reading.
    over: Count<Sample, u64>,
    /// Samples at full scale since the listener joined, as last told.
    counted: Count<Sample, u64>,
}

impl Channel {
    const SILENT: Self = Self {
        peak: SILENCE_DBFS,
        power: 0.0,
        held: SILENCE_DBFS,
        over: Count::new(0),
        counted: Count::new(0),
    };

    fn add(&mut self, level: &ChannelLevel) {
        self.peak = self.peak.max(level.peak.get());
        let rms = level.rms.get();
        if rms > SILENCE_DBFS {
            self.power += 10_f64.powf(f64::from(rms) / 10.0);
        }
        self.held = level.held.get();
        let counted = level.full_scale;
        // fewer than before: a new stream whose position ran past the old one's
        let new = counted.get().checked_sub(self.counted.get()).unwrap_or(counted.get());
        self.over = Count::new(self.over.get().saturating_add(new));
        self.counted = counted;
    }

    /// The channel over `windows` windows.
    fn reading(&self, windows: f64) -> ChannelReadingOwned {
        ChannelReadingOwned::Level {
            peak: level(f64::from(self.peak)),
            average: (self.power > 0.0).then(|| 10.0 * (self.power / windows).log10()).and_then(level),
            held: level(f64::from(self.held)),
            over: self.over,
        }
    }
}

impl Gathered {
    /// Adds the window `levels`; `false` for one it holds already.
    fn add(&mut self, levels: &LevelsOwned) -> bool {
        let before = self.at.replace(levels.at.get());
        if before == Some(levels.at.get()) {
            return false;
        }
        if before.is_some_and(|before| before > levels.at.get()) {
            // a stream opened anew: it counts its samples at full scale from 0 again
            self.channels.iter_mut().for_each(|channel| channel.counted = Count::new(0));
        }
        if self.channels.len() != levels.channels.len().min(READING_CHANNELS_MAX) {
            // the first window, or a stream opened anew with other channels
            let channels = vec![Channel::SILENT; levels.channels.len().min(READING_CHANNELS_MAX)];
            *self = Self { at: self.at, channels, ..Self::default() };
        }
        self.length = self.length.saturating_add(levels.window);
        self.windows += 1.0;
        for (channel, level) in self.channels.iter_mut().zip(&levels.channels) {
            channel.add(level);
        }
        true
    }

    /// The channels and the length of the reading, and starts the next one.
    fn take(&mut self) -> (Vec<ChannelReadingOwned>, Nanos<u64>) {
        let channels = self.channels.iter().map(|channel| channel.reading(self.windows)).collect();
        for channel in &mut self.channels {
            *channel = Channel { counted: channel.counted, ..Channel::SILENT };
        }
        self.windows = 0.0;
        (channels, core::mem::take(&mut self.length))
    }
}

/// `dbfs` in tenths of a decibel; `None` for the level of nothing but zeros.
fn level(dbfs: f64) -> Option<Db> {
    let tenths = (dbfs * 10.0).round().clamp(f64::from(i16::MIN), f64::from(i16::MAX));
    #[expect(clippy::cast_possible_truncation, reason = "clamped to the range of an i16")]
    let level = Db::new(tenths as i16);
    (dbfs > f64::from(SILENCE_DBFS)).then_some(level)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_audio_in::{LEVEL_WINDOW, Level, PEAK_HOLD};
    use ww_si::Index;

    fn window(at: u64, peak: f32, rms: f32, full_scale: u64) -> LevelsOwned {
        let level = |dbfs| Level::try_new(dbfs).expect("finite");
        let channel = ChannelLevel {
            peak: level(peak),
            rms: level(rms),
            held: level(-1.0),
            full_scale: Count::new(full_scale),
        };
        LevelsOwned {
            at: Index::new(at),
            window: LEVEL_WINDOW,
            hold: PEAK_HOLD,
            channels: vec![channel],
        }
    }

    fn told(gathered: &mut Gathered) -> (Option<Db>, Option<Db>, u64) {
        let (channels, _) = gathered.take();
        let [ChannelReadingOwned::Level { peak, average, over, .. }] = channels.as_slice() else {
            panic!("one channel of sound: {channels:?}")
        };
        (*peak, *average, over.get())
    }

    #[test]
    fn a_reading_has_the_highest_peak_and_the_mean_power_of_its_windows() {
        let mut gathered = Gathered::default();
        assert!(gathered.add(&window(960, -6.0, -10.0, 0)), "a first window");
        assert!(gathered.add(&window(1_920, -3.0, SILENCE_DBFS, 0)), "a second window");
        assert_eq!(gathered.length, Nanos::new(40_000_000), "two windows of 20 ms");
        // half the power of -10 dB is -13 dB
        assert_eq!(told(&mut gathered), (Some(Db::new(-30)), Some(Db::new(-130)), 0), "the two together");
    }

    #[test]
    fn a_window_told_twice_counts_once() {
        let mut gathered = Gathered::default();
        assert!(gathered.add(&window(960, -6.0, -10.0, 3)), "new");
        assert!(!gathered.add(&window(960, -6.0, -10.0, 3)), "the same again");
        assert_eq!(gathered.length, Nanos::new(20_000_000), "one window");
    }

    #[test]
    fn samples_at_full_scale_are_told_in_the_reading_they_came_in() {
        let mut gathered = Gathered::default();
        gathered.add(&window(960, 0.0, -10.0, 3));
        assert_eq!(told(&mut gathered).2, 3, "three came");
        gathered.add(&window(1_920, 0.0, -10.0, 5));
        assert_eq!(told(&mut gathered).2, 2, "two more came");
        gathered.add(&window(960, 0.0, -10.0, 1));
        assert_eq!(told(&mut gathered).2, 1, "a new stream counts from 0");
        gathered.add(&window(1_920, 0.0, -10.0, 5));
        assert_eq!(told(&mut gathered).2, 4, "four more came");
        gathered.add(&window(960, 0.0, -10.0, 37));
        assert_eq!(told(&mut gathered).2, 37, "a new stream that clipped more than the one before counts in full");
    }

    #[test]
    fn a_channel_of_zeros_has_no_level() {
        let mut gathered = Gathered::default();
        gathered.add(&window(960, SILENCE_DBFS, SILENCE_DBFS, 0));
        assert_eq!(told(&mut gathered), (None, None, 0), "silence is no number");
    }
}
