//! A sound card as an input of the session (REC-13): what it is, its levels without a recording, its rate and bits.
//!
//! The card's server keeps one stream for everybody who listens; a recording at the same rate and bits joins it, and it
//! closes a moment after the last one left. A follower waits beside a card another program uses, or that is unplugged,
//! and listens by itself once it can.

use super::format;
use super::{Card, SessionNow, clipped};
use crate::readings::{InputReadings, ReadingsError};
use eventfull_audio_in::{
    Activity, AudioInput, Format, HolderOwned, Presence, RefusalOwned, SameDeviceOwned, SessionOwned, StateOwned, UserOwned, users,
};
use std::sync::Arc;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{
    INPUT_CHOICES_MAX, INPUT_USERS_MAX, InputChoiceOwned, InputFormat, InputInfoOwned, InputScaleOwned, InputState, InputUserOwned,
    SOURCE_NAME_MAX, SourceReadingOwned, WhenBack,
};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::shrink_wrap::MaxLen;
use ww_si::Millis;

/// The processes that stream for a sound server, whose session manager may hold the reservation in another one.
const SERVERS: [&str; 4] = ["pipewire", "pipewire-pulse", "wireplumber", "pulseaudio"];

/// The endpoint of `card` as the input `source` of a session.
pub(super) struct Readings<I: AudioInput<Stream: Send> + Send + Sync + 'static>(Arc<Input<I>>);

/// What the calls and the followers of an input share.
struct Input<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    card: Arc<Card<I>>,
    source: SourceRefOwned,
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "only a follower reads the time, and the web has none")
    )]
    now: SessionNow,
}

impl<I> Readings<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// `card` as `source`; `now` tells the session's time.
    pub(super) fn new(card: Arc<Card<I>>, source: SourceRefOwned, now: SessionNow) -> Self {
        Self(Arc::new(Input { card, source, now }))
    }
}

impl<I> InputReadings for Readings<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn info(&self) -> BoxFuture<'_, Result<InputInfoOwned, ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(async move { off_thread(move || input.info()).await?.map_err(refused) })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn follow(&self, every: Millis<u32>, take_over: bool) -> BoxFuture<'_, Result<ItemStream<SourceReadingOwned>, ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(follower::start(input, every, take_over))
    }

    /// The web reaches no sound card.
    #[cfg(target_arch = "wasm32")]
    fn follow(&self, _every: Millis<u32>, _take_over: bool) -> BoxFuture<'_, Result<ItemStream<SourceReadingOwned>, ReadingsError>> {
        Box::pin(core::future::ready(Err(ReadingsError::NotOffered)))
    }

    fn set_format(&self, format: InputFormat) -> BoxFuture<'_, Result<(), ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(async move { off_thread(move || input.set_format(&format)).await? })
    }
}

impl<I> Input<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// What the input is now.
    fn info(&self) -> Result<InputInfoOwned, RefusalOwned> {
        let server = &self.card.server;
        // read once, so that a card unplugged meanwhile is no fault
        let now = match server.state() {
            Ok(now) => Some(now).filter(|now| now.presence == Presence::Active),
            Err(refusal) if away(&refusal) == Some(InputState::Absent) => None,
            Err(refusal) => return Err(refusal),
        };
        let users = now.as_ref().map(|now| users(now, std::process::id())).unwrap_or_default();
        let state = match server.activity() {
            _ if now.is_none() => InputState::Absent,
            Activity::Listening | Activity::Recording => InputState::Listening,
            Activity::Closed | Activity::Unknown(_) if users.is_empty() => InputState::Closed,
            Activity::Closed | Activity::Unknown(_) => InputState::Held,
        };
        let (state, formats) = match server.probe() {
            Ok(probe) => (state, probe.formats),
            // a card that is held or gone may not tell them: the input still says where it stands
            Err(_untold) if matches!(state, InputState::Absent | InputState::Held) => (state, Vec::new()),
            Err(refusal) => (away(&refusal).ok_or(refusal)?, Vec::new()),
        };
        let same_device = now.map(staying).unwrap_or_default();
        let next = self.card.next().ok();
        Ok(InputInfoOwned {
            source: self.source.clone(),
            state,
            users: told_users(users),
            scale: InputScaleOwned::FullScale,
            format: next.as_ref().map(|next| format::told(&next.format, next.period)),
            choices: choices(&formats, &same_device),
            second: next.as_ref().map(|next| format::second(&next.format)),
            when_back: WhenBack::Resume,
            recording: None,
            // the backends open the card alone, for listening too
            listening_takes: true,
        })
    }

    /// Sets what the next recordings take. Who listens goes on, at the new rate and bits.
    fn set_format(&self, asked: &InputFormat) -> Result<(), ReadingsError> {
        let server = &self.card.server;
        let probe = server.probe().map_err(refused)?;
        let format = format::of(&probe.formats, asked).ok_or(ReadingsError::NoSuchFormat)?;
        let period = format::period(asked.block, probe.periods).ok_or(ReadingsError::NoSuchFormat)?;
        if server.format() != Some(format) || server.period() != period {
            // a card that refuses the new format keeps the old one, for those who listen and for the next recording
            if server.activity() == Activity::Listening {
                drop(server.listen(format, period, false).map_err(refused)?);
            }
            self.card.choose(format, period).map_err(ReadingsError::Device)?;
        }
        self.card.remembered.choose(server.id(), format::told(&format, period));
        Ok(())
    }
}

/// The other endpoints of the device in `state` with the programs that keep them while this one opens: a sound server
/// that holds the device's reservation gives the whole device to a recording, so its streams there hold nothing.
fn staying(state: StateOwned) -> Vec<SameDeviceOwned> {
    let StateOwned { mut same_device, reserved, .. } = state;
    if let Some(holder) = &reserved {
        for other in &mut same_device {
            other.sessions.retain(|session| !yields(session, holder));
        }
    }
    same_device
}

/// Whether `session` ends as `holder` gives up the device's reservation.
fn yields(session: &SessionOwned, holder: &HolderOwned) -> bool {
    let is_server = |name: &str| SERVERS.contains(&name);
    holder.process == Some(session.process) || (is_server(&holder.process_name) && is_server(&session.name))
}

/// The rates and bits of `formats`, each with why it cannot be chosen now: another endpoint of the same device, one of
/// `same_device`, holds the device at another rate.
fn choices(formats: &[Format], same_device: &[SameDeviceOwned]) -> MaxLen<Vec<InputChoiceOwned>, INPUT_CHOICES_MAX> {
    let choice = |(rate, bits)| {
        let holder = same_device.iter().find(|other| other.blocks(rate));
        InputChoiceOwned {
            rate: format::rate(rate),
            bits: Some(bits),
            refused: holder.map(|holder| short(&holder.to_string())),
        }
    };
    let choices = format::offered(formats).into_iter().take(INPUT_CHOICES_MAX).map(choice).collect();
    MaxLen::new(choices).expect("cut to what an input lists")
}

/// `users` as an input tells them, at most [INPUT_USERS_MAX].
fn told_users(users: Vec<UserOwned>) -> MaxLen<Vec<InputUserOwned>, INPUT_USERS_MAX> {
    let told = |user: UserOwned| InputUserOwned {
        name: user.name.as_deref().map(short::<SOURCE_NAME_MAX>),
        through: user.through.as_deref().map(short::<SOURCE_NAME_MAX>),
    };
    let users = users.into_iter().take(INPUT_USERS_MAX).map(told).collect();
    MaxLen::new(users).expect("cut to what an input lists")
}

/// `text`, clipped to `N` bytes.
fn short<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(clipped::<N>(text)).expect("clipped to it")
}

/// Where an input stands whose stream did not open because of `refusal`; `None` for a refusal that is a fault.
pub(super) fn away(refusal: &RefusalOwned) -> Option<InputState> {
    match refusal {
        RefusalOwned::Held { .. } | RefusalOwned::InUse => Some(InputState::Held),
        // the same device's output holds it at another rate
        RefusalOwned::FormatRefused { held, .. } if !held.is_empty() => Some(InputState::Held),
        RefusalOwned::EndpointGone | RefusalOwned::NoSuchEndpoint { .. } => Some(InputState::Absent),
        _ => None,
    }
}

/// `refusal` as the answer of a call.
fn refused(refusal: RefusalOwned) -> ReadingsError {
    match away(&refusal) {
        Some(InputState::Held) => ReadingsError::InUse,
        _ => ReadingsError::Device(Error::unavailable(refusal)),
    }
}

/// Runs `work`, which waits for the card, on a thread of its own.
#[cfg(not(target_arch = "wasm32"))]
async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, ReadingsError> {
    let (answer, answered) = tokio::sync::oneshot::channel();
    let ask = move || {
        // nobody waits any more when the call was dropped
        let _dropped = answer.send(work());
    };
    let thread = std::thread::Builder::new().name("sound-ask".to_owned()).spawn(ask);
    thread.map_err(|e| ReadingsError::Device(Error::internal(e)))?;
    answered.await.map_err(|e| ReadingsError::Device(Error::internal(e)))
}

/// Runs `work` here: the web has no thread to spare, and no sound card that lets it wait.
#[cfg(target_arch = "wasm32")]
fn off_thread<T>(work: impl FnOnce() -> T) -> core::future::Ready<Result<T, ReadingsError>> {
    core::future::ready(Ok(work()))
}

/// One follower of an input: a thread that listens and gives a reading each time enough windows went by.
#[cfg(not(target_arch = "wasm32"))]
mod follower {
    use super::{Input, away, refused};
    use crate::readings::ReadingsError;
    use core::future::{Future, poll_fn};
    use eventfull_audio_in::{AudioInput, ChannelLevel, LevelsOwned, Listener, Presence, RefusalOwned, SILENCE_DBFS};
    use futures_lite::future::or;
    use std::sync::Arc;
    use sw_api::sw_session_api::{ChannelReadingOwned, Db, InputState, READING_CHANNELS_MAX, READING_MIN, SourceReadingOwned};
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
        /// program that uses it loses it only with `take_over`.
        fn listen(&self, take_over: bool) -> Result<Option<Listener>, RefusalOwned> {
            let card = &self.input.card;
            if card.server.state()?.presence != Presence::Active {
                return Ok(None);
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
}
