//! `session.inputs`: what each input is and the rate and bits it records at (REC-17), its level without a recording
//! (REC-16), and what happens when its device comes back (REC-19).
//!
//! The device tells the rest through [InputReadings]; the session adds its recording and whether it waits. A reader
//! follows each of its sources by itself (`Follower`), so a device that leaves ends no other's readings, and its own go
//! on once it is back.

mod listed;
mod recording;

use self::listed::{closed_card, not_told, open_inputs, waiting_input, with_recording};
use self::recording::{Kept, Running, recording_of, running_in};
use crate::cuts::Cut;
use crate::host::{RecordHost, RecordedSession as _};
use crate::hub::HubArea;
use crate::sources::{closed_cards, connect_closed, device_key, opened, readings_of, slot_of_source, streaming_under};
use crate::state::inputs::WHEN_BACK_MAX;
use crate::streaming::Connection;
use core::task::Poll;
use futures_lite::{StreamExt as _, stream};
use std::sync::{Arc, Weak};
use sw_api_types::{LookupError, SessionSpan, SessionTime, SourceRefOwned};
use sw_devices::{InputReadings, ReadingsError};
use sw_devices_api::Hub as _;
use sw_session_api::{
    ChangeKind, InputFormat, InputInfoOwned, InputMode, InputRecording, InputState, READING_MAX, READING_MIN, READINGS_SOURCES_MAX,
    SOURCES_MAX, SessionError, SourceReadingOwned, WATCH_NAME_MAX, WhenBack,
};
use sw_session_host::calls::{invalid, too_many};
use sw_session_host::host::blocking;
use sw_session_host::recorders::source_ref;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream, item_stream};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// Why an input of a device that is away is not read or set.
const AWAY: &str = "the device of this input is not connected";
/// Why a recording is not tried again.
const NOT_STUCK: &str = "no recording of this input failed to go on; one whose device is away goes on once it is back";
/// Why an input whose device is there gives no reading.
const ENDED: &str = "the stream of this input ended before it gave a reading";
/// Why a time between readings is refused.
const EVERY: &str = "a reading takes 10 ms to 60 s";
/// The name of the work that reads what the recordings of the inputs hold.
const RECORDINGS: &str = "sw-inputs-recordings";
/// How often a reader reads again what a running recording holds, and looks for a device that left.
const LOOK_AGAIN: Nanos<i64> = Nanos::new(1_000_000_000);

/// What a command of the level answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The `inputs` level of `session`, as the app `H` serves it.
pub struct InputsLevel<'a, H> {
    /// The process whose devices are the inputs.
    process: &'a Arc<H>,
}

impl<'a, H: RecordHost> InputsLevel<'a, H> {
    pub fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    /// The input `source`, a found card that is closed connected first; `None` while its device is away.
    async fn connected(&self, cx: &CallContext, source: &SourceRefOwned) -> Reply<Option<Input>> {
        has_level(source)?;
        connect_closed(self.process, cx, &source.role).await?;
        input(self.process, cx, source).await
    }

    /// The readings of `sources`, one after the other as they come.
    async fn follow(&self, cx: &CallContext, sources: Vec<SourceRefOwned>, ask: Ask) -> Reply<ItemStream<SourceReadingOwned>> {
        within_limits(ask.every, 1)?;
        let mut followed: Vec<SourceRefOwned> = Vec::new();
        let mut readings = Vec::new();
        for source in sources {
            if followed.contains(&source) {
                continue;
            }
            has_level(&source)?;
            followed.push(source.clone());
            let mut follower = Follower::new(self.process, *cx, source, ask);
            match follower.begin(self.process, cx).await {
                Ok(()) => {}
                // no such input: the caller asked for the wrong thing
                Err(error @ CallError::Api(SessionError::Lookup { .. } | SessionError::NoReading)) => return Err(error),
                // one that does not answer now keeps the level of no other away
                Err(error) => follower.not_read(&error),
            }
            readings.push(follower.readings());
        }
        Ok(merged(readings))
    }
}

/// Refuses a camera (CAM-4): it has no level, and no command of the inputs opens it. The commands of `camera` alone do, and
/// `capture.record`.
fn has_level(source: &SourceRefOwned) -> Reply<()> {
    if is_camera(source) {
        Err(CallError::Api(SessionError::NoReading))
    } else {
        Ok(())
    }
}

/// Whether `source` is a camera of this PC.
fn is_camera(source: &SourceRefOwned) -> bool {
    sw_camera_api::is_camera(source.role.0.as_str(), source.path.as_str())
}

/// How a reader asks for its readings.
#[derive(Clone, Copy)]
struct Ask {
    every: Millis<u32>,
    /// Whether an input is taken from another program.
    take_over: bool,
}

/// An input of an open device.
struct Input {
    readings: Arc<dyn InputReadings>,
    kept: Kept,
    /// The connection of its device.
    connection: Option<Connection>,
}

/// The connection of the device of `source` now, or of the module it is in; `None` while there is none.
fn connection<H: RecordHost>(process: &H, source: &SourceRefOwned) -> Option<Connection> {
    if let Some(slot) = slot_of_source(process, source) {
        return Connection::of_module(&slot);
    }
    let slots = process.devices().mounted();
    let (_, slot) = slots.iter().find(|(mounted, _)| mounted == source.role.0.as_str())?;
    Connection::of_device(slot)
}

/// The input `source`; `None` while its device is away or does not answer.
async fn input<H: RecordHost>(process: &Arc<H>, cx: &CallContext, source: &SourceRefOwned) -> Reply<Option<Input>> {
    // taken first: a device that is swapped meanwhile is looked for again
    let connection = connection(&**process, source);
    let devices = streaming_under(&**process, cx, source.role.0.as_str()).await;
    if devices.is_empty() {
        bound_key(process, cx, source).await?;
        return Ok(None);
    }
    // nothing is loaded in its slot now
    if connection.is_none() && slot_of_source(&**process, source).is_some() {
        return Ok(None);
    }
    for device in &devices {
        let Some(stream) = device.streams.iter().find(|stream| source_ref(&device.role, stream) == *source) else {
            continue;
        };
        let readings = readings_of(&**process, device, stream).ok_or(CallError::Api(SessionError::NoReading))?;
        let kept = device.sound.as_ref().map_or(Kept::Tracks, |sound| Kept::Takes(Some(Arc::clone(sound))));
        return Ok(Some(Input { readings, kept, connection }));
    }
    Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownSource }))
}

/// The key of the device of `source`, also while it is away or not open.
async fn bound_key<H: RecordHost>(process: &Arc<H>, cx: &CallContext, source: &SourceRefOwned) -> Reply<String> {
    let role = source.role.0.as_str();
    if is_camera(source) {
        return Ok(role.to_owned());
    }
    if process.devices().key_of(role).is_some() {
        return Ok(device_key(&**process, role));
    }
    // a hub that does not answer knows no more than the slots do
    let bindings = HubArea::new(process).roles(cx).await.map(MaxLen::into_inner).unwrap_or_default();
    let binding = bindings.into_iter().find(|binding| binding.role == source.role);
    let known = binding.is_some() || process.devices().mounted().iter().any(|(mounted, _)| mounted == role);
    match binding.and_then(|binding| binding.device) {
        Some(key) => Ok(key.0.into_inner()),
        None if known => Ok(device_key(&**process, role)),
        None => Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownRole })),
    }
}

/// Whether a reading may take `time`, argument `arg` of the call.
fn within_limits(time: Millis<u32>, arg: u8) -> Reply<()> {
    if (READING_MIN..=READING_MAX).contains(&time) {
        Ok(())
    } else {
        Err(invalid(arg, EVERY))
    }
}

/// Why an input is not read or set, as the command answers.
fn refused(error: ReadingsError) -> CallError<SessionError> {
    match error {
        ReadingsError::NotOffered => CallError::Api(SessionError::NoReading),
        ReadingsError::NoSuchFormat => CallError::Api(SessionError::NoSuchFormat),
        ReadingsError::InUse => CallError::Api(SessionError::InUse),
        ReadingsError::Device(error) => error.into(),
    }
}

/// The session that records `source` now.
fn recording_session<H: RecordHost>(process: &H, source: &SourceRefOwned) -> Option<Arc<H::Session>> {
    process.sessions().into_iter().find(|session| crate::stop::recorded(&**session).contains(source))
}

impl<H: RecordHost> sw_session_api::inputs::Inputs for InputsLevel<'_, H> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<InputInfoOwned>, SOURCES_MAX>> {
        let process = self.process;
        let mut told = open_inputs(process, cx).await;
        for card in closed_cards(process, cx).await {
            if told.iter().all(|(info, _)| info.source.role.0.as_str() != card.role) {
                told.push(closed_card(&**process, &card));
            }
        }
        told.extend(process.outside_inputs().await.into_iter().map(|(info, _)| listed::outside(&**process, info)));
        for away in process.inputs().away() {
            match told.iter_mut().find(|(info, _)| info.source == away.info.source) {
                Some((info, _)) => {
                    info.state = InputState::Waiting;
                    info.stuck = away.stuck;
                }
                None => told.push(waiting_input(&**process, away)),
            }
        }
        if told.len() > SOURCES_MAX {
            return Err(too_many(SOURCES_MAX));
        }
        let (owner, own) = (Arc::clone(process), process.session_of(cx)?);
        let tasks = Arc::clone(own.tasks());
        let told = blocking(&*tasks, RECORDINGS, move || {
            told.into_iter().map(|one| with_recording(&*owner, &own, one)).collect::<Vec<_>>()
        })
        .await?;
        Ok(MaxLen::new(told).expect("checked against SOURCES_MAX"))
    }

    async fn readings(
        &self,
        cx: &CallContext,
        sources: MaxLen<Vec<SourceRefOwned>, READINGS_SOURCES_MAX>,
        every: Millis<u32>,
        take_over: bool,
    ) -> Result<Result<((), ItemStream<SourceReadingOwned>), SessionError>, Error> {
        match self.follow(cx, sources.into_inner(), Ask { every, take_over }).await {
            Ok(readings) => Ok(Ok(((), readings))),
            Err(error) => error.into_api().map(Err),
        }
    }

    async fn reading(&self, cx: &CallContext, source: SourceRefOwned, over: Millis<u32>) -> Reply<SourceReadingOwned> {
        within_limits(over, 1)?;
        let input = self.connected(cx, &source).await?.ok_or_else(|| Error::unavailable(AWAY))?;
        let mut follower = Follower::new(self.process, *cx, source, Ask { every: over, take_over: false });
        follower.join(input).await.map_err(refused)?;
        let reading = follower.next().await.ok_or_else(|| Error::unavailable(AWAY))?;
        match reading.state {
            InputState::Held => Err(CallError::Api(SessionError::InUse)),
            // one that waits may be read already: its device is back on another port
            InputState::Absent | InputState::Waiting if reading.channels.is_empty() => Err(Error::unavailable(AWAY).into()),
            InputState::Closed if reading.channels.is_empty() => Err(Error::unavailable(ENDED).into()),
            _ => Ok(reading),
        }
    }

    async fn set_format(&self, cx: &CallContext, source: SourceRefOwned, format: InputFormat) -> Reply<()> {
        if recording_session(&**self.process, &source).is_some() {
            return Err(CallError::Api(SessionError::Records));
        }
        let input = self.connected(cx, &source).await?.ok_or_else(|| Error::unavailable(AWAY))?;
        input.readings.set_format(format).await.map_err(refused)?;
        self.process.note(ChangeKind::Sources);
        Ok(())
    }

    async fn set_mode(&self, cx: &CallContext, source: SourceRefOwned, mode: InputMode) -> Reply<()> {
        if matches!(mode, InputMode::Unknown(_)) {
            return Err(invalid(1, "this build does not know this mode"));
        }
        if recording_session(&**self.process, &source).is_some() {
            return Err(CallError::Api(SessionError::Records));
        }
        let input = self.connected(cx, &source).await?.ok_or_else(|| Error::unavailable(AWAY))?;
        input.readings.set_mode(mode).await.map_err(refused)?;
        self.process.note(ChangeKind::Sources);
        Ok(())
    }

    async fn ask_rates(&self, cx: &CallContext, source: SourceRefOwned) -> Reply<()> {
        let input = self.connected(cx, &source).await?.ok_or_else(|| Error::unavailable(AWAY))?;
        input.readings.ask_rates().await.map_err(refused)?;
        self.process.note(ChangeKind::Sources);
        Ok(())
    }

    async fn record_on(&self, _cx: &CallContext, source: SourceRefOwned) -> Reply<()> {
        if !self.process.inputs().record_on(&source) {
            return Err(invalid(0, NOT_STUCK));
        }
        self.process.note(ChangeKind::Sources);
        Ok(())
    }

    async fn watch_register(
        &self,
        cx: &CallContext,
        bus: SourceRefOwned,
        address: u8,
        map: MaxLen<String, WATCH_NAME_MAX>,
        register: MaxLen<String, WATCH_NAME_MAX>,
        every: Millis<u32>,
    ) -> Reply<SourceRefOwned> {
        let of = self.process.fixed_of(cx)?;
        let map = self.process.regmap(cx, map.into_inner()).await.map_err(|why| invalid(2, &why))?;
        let asked = crate::registers::Asked { bus: &bus, address, register: &register, every };
        crate::registers::watch(self.process, cx, &of, &map, &asked).await
    }

    async fn unwatch(&self, cx: &CallContext, source: SourceRefOwned) -> Reply<()> {
        crate::registers::unwatch(&**self.process, &self.process.fixed_of(cx)?, &source)
    }

    // Kept by the device, so it holds for each of its inputs.
    async fn when_back(&self, cx: &CallContext, source: SourceRefOwned, then: WhenBack) -> Reply<()> {
        if matches!(then, WhenBack::Unknown(_)) {
            return Err(invalid(1, "this build does not know this choice"));
        }
        let process = self.process;
        let cut = Cut::begun(&**process, cx, "session.inputs.when_back");
        let key = bound_key(process, cx, &source).await?;
        // a wait that ends may end the recording of another project
        let _taken = cut.take(Some(&[source.role.0.as_str()]))?;
        if !process.inputs().set_when_back(&key, then) {
            return Err(too_many(WHEN_BACK_MAX));
        }
        if then == WhenBack::Wait {
            process.inputs().stop_waiting(|waiting| waiting.role == source.role);
        }
        process.note(ChangeKind::Sources);
        Ok(())
    }
}

/// Where an input stands whose device says `state`, as the session knows whether it `records` or `waits`. A source that
/// waits is one of its recording all the same, and writes nothing, also while a device is under its role again.
fn stands(state: InputState, records: bool, waits: bool) -> InputState {
    match state {
        InputState::Absent | InputState::Closed | InputState::Listening if waits => InputState::Waiting,
        InputState::Closed | InputState::Listening if records => InputState::Recording,
        state => state,
    }
}

/// One source of a reader: its readings while its device is there, and readings that say so while it is not.
struct Follower<H> {
    /// Weak: a reader does not keep the process.
    process: Weak<H>,
    cx: CallContext,
    source: SourceRefOwned,
    /// An input is taken from another program only until it is first read.
    ask: Ask,
    /// The readings of the device; `None` while it is away.
    readings: Option<ItemStream<SourceReadingOwned>>,
    /// Whether the stream they come from was heard since it was opened: one that ends then is opened again before
    /// anything is told of it.
    was_heard: bool,
    /// Whether the stream was opened again and nothing was told since: the next reading is also of the time between.
    is_reopened: bool,
    /// Why it was not read last, so that this is logged once.
    not_read: Option<String>,
    /// The connection the readings come from.
    connection: Option<Connection>,
    kept: Kept,
    /// The end of the last reading.
    told: SessionTime,
    /// When its device was looked for last.
    looked: SessionTime,
    /// What its running recording held, which one that was, and when it was read.
    recording: Option<(SessionTime, Option<Running>, InputRecording)>,
}

impl<H: RecordHost> Follower<H> {
    fn new(process: &Arc<H>, mut cx: CallContext, source: SourceRefOwned, ask: Ask) -> Self {
        // the readings go on past the time the call had
        cx.deadline = None;
        let now = process.clock().now();
        Self {
            process: Arc::downgrade(process),
            cx,
            source,
            ask,
            readings: None,
            was_heard: false,
            is_reopened: false,
            not_read: None,
            connection: None,
            kept: Kept::Tracks,
            told: now,
            looked: now,
            recording: None,
        }
    }

    /// Reads its device from now on, a found card that is closed connected first. The only place that connects one: a
    /// card somebody disconnects later stays closed, however often its reader looks for it.
    async fn begin(&mut self, process: &Arc<H>, cx: &CallContext) -> Reply<()> {
        connect_closed(process, cx, &self.source.role).await?;
        self.start(process, cx).await
    }

    /// Reads its device from now on; does nothing while it is away.
    async fn start(&mut self, process: &Arc<H>, cx: &CallContext) -> Reply<()> {
        match input(process, cx, &self.source).await? {
            Some(input) => self.join(input).await.map_err(refused),
            None => Ok(()),
        }
    }

    /// Its device is not read because of `error`, which is logged unless it is the same as before.
    fn not_read(&mut self, error: &CallError<SessionError>) {
        let error = error.to_string();
        if self.not_read.as_ref() != Some(&error) {
            not_told(self.source.role.0.as_str(), &error);
            self.not_read = Some(error);
        }
    }

    /// Reads `input` from now on.
    async fn join(&mut self, input: Input) -> Result<(), ReadingsError> {
        let followed = input.readings.follow(self.ask.every, self.ask.take_over).await;
        let error = match &followed {
            Ok(_) => None,
            Err(ReadingsError::Device(error)) => Some(error),
            // the input is there: it is not read so
            Err(_) => return followed.map(drop),
        };
        if let Some(process) = self.process.upgrade() {
            opened(&*process, &self.source, input.connection.as_ref(), error);
        }
        self.readings = Some(followed?);
        self.was_heard = false;
        self.connection = input.connection;
        self.kept = input.kept;
        self.ask.take_over = false;
        self.not_read = None;
        Ok(())
    }

    /// Its readings as a stream; it ends with the process.
    fn readings(self) -> ItemStream<SourceReadingOwned> {
        item_stream(stream::unfold(self, |mut follower| async move {
            let reading = follower.next().await?;
            Some((Ok(reading), follower))
        }))
    }

    /// The next reading; `None` once the process is gone.
    async fn next(&mut self) -> Option<SourceReadingOwned> {
        while let Some(readings) = &mut self.readings {
            let next = readings.next().await;
            let is_mounted = self.is_mounted();
            match next {
                Some(Ok(mut reading)) if is_mounted => {
                    if core::mem::take(&mut self.is_reopened) {
                        reading.over = SessionSpan::new(reading.at.raw().saturating_sub(self.told.raw()).max(0));
                    }
                    self.was_heard = reading.state == InputState::Listening;
                    return self.complete(reading).await;
                }
                // the device left its role; its streams need not end by that
                Some(Ok(_)) => self.was_heard = false,
                Some(Err(error)) => {
                    self.was_heard = false;
                    not_told(self.source.role.0.as_str(), &error);
                }
                None => {}
            }
            self.readings = None;
            if !is_mounted {
                return self.unread().await;
            }
            if self.was_heard && !self.reopened().await? {
                return self.unread().await;
            }
        }
        self.away().await
    }

    /// Opens the stream of a device that is there again, after it ended: at once, or a second after it was opened last.
    /// Nothing is told meanwhile, so the input stands as it did. False once the device left or does not open it.
    async fn reopened(&mut self) -> Option<bool> {
        loop {
            let look = self.looks_at();
            let clock = Arc::clone(self.process.upgrade()?.clock());
            let next = clock.now().raw().saturating_add(self.every());
            clock.sleep_until(SessionTime::new(Nanos::new(next.min(look)))).await;
            if !self.is_mounted() {
                return Some(false);
            }
            let process = self.process.upgrade()?;
            let now = process.clock().now();
            if now.raw() >= look {
                self.look(&process, now).await;
                self.is_reopened = self.readings.is_some();
                return Some(self.is_reopened);
            }
        }
    }

    /// The time between two readings, in nanoseconds.
    fn every(&self) -> i64 {
        i64::from(self.ask.every.get()).saturating_mul(1_000_000)
    }

    /// When its device is looked for next, in nanoseconds of the session.
    fn looks_at(&self) -> i64 {
        self.looked.raw().saturating_add(LOOK_AGAIN.get())
    }

    /// Looks for its device `now` and reads it if it is there; one that still refuses is asked again next time.
    async fn look(&mut self, process: &Arc<H>, now: SessionTime) {
        self.looked = now;
        let cx = self.cx;
        if let Err(error) = self.start(process, &cx).await {
            self.not_read(&error);
        }
    }

    /// Whether the device it reads is still the one under the role.
    fn is_mounted(&self) -> bool {
        let Some(process) = self.process.upgrade() else {
            return false;
        };
        let now = connection(&*process, &self.source);
        matches!((&self.connection, &now), (Some(read), Some(now)) if read.is(now))
    }

    /// The reading of an input whose device is away: at the time of the next one, or as soon as the device is back,
    /// which is looked for about once a second.
    async fn away(&mut self) -> Option<SourceReadingOwned> {
        let due = self.told.raw().saturating_add(self.every());
        loop {
            let look = self.looks_at();
            // the process is not kept over the wait
            let wait = self.process.upgrade()?.clock().sleep_until(SessionTime::new(Nanos::new(due.min(look))));
            wait.await;
            let process = self.process.upgrade()?;
            let now = process.clock().now();
            if now.raw() >= look {
                self.look(&process, now).await;
            }
            if now.raw() >= due || self.readings.is_some() {
                break;
            }
        }
        self.unread().await
    }

    /// The reading of an input that is not read now: its device is away, or there and gives nothing.
    async fn unread(&mut self) -> Option<SourceReadingOwned> {
        self.is_reopened = false;
        let process = self.process.upgrade()?;
        let now = process.clock().now();
        let is_there = connection(&*process, &self.source).is_some();
        let reading = SourceReadingOwned {
            source: self.source.clone(),
            state: if is_there { InputState::Closed } else { InputState::Absent },
            at: now,
            over: SessionSpan::new(now.raw().saturating_sub(self.told.raw())),
            channels: MaxLen::new(Vec::new()).expect("empty fits"),
            recording: None,
        };
        drop(process);
        self.complete(reading).await
    }

    /// `reading` with what the session knows: whether the input records or waits, and its recording that runs.
    async fn complete(&mut self, reading: SourceReadingOwned) -> Option<SourceReadingOwned> {
        let process = self.process.upgrade()?;
        self.told = reading.at;
        let session = recording_session(&*process, &self.source);
        let state = stands(reading.state, session.is_some(), process.inputs().waiting().contains(&self.source));
        let recording = match session {
            Some(session) => self.running(session, reading.at).await,
            None => {
                self.recording = None;
                None
            }
        };
        Some(SourceReadingOwned { state, recording, ..reading })
    }

    /// The recording of the source that runs in `session`, as it is `at` a time: read from the store about once a
    /// second, only its length moves in between.
    async fn running(&mut self, session: Arc<H::Session>, at: SessionTime) -> Option<InputRecording> {
        let runs = running_in(&*session, &self.kept);
        let before = self.recording.filter(|(_, which, _)| *which == runs);
        if let Some((read, _, known)) = before {
            let since_read = at.raw().saturating_sub(read.raw()).max(0);
            if since_read < LOOK_AGAIN.get() {
                // up to its last take while no take runs
                let grown = if runs.is_some() { since_read } else { 0 };
                let length = SessionSpan::new(known.length.get().saturating_add(grown));
                return Some(InputRecording { length, ..known });
            }
        }
        let (source, kept) = (self.source.clone(), self.kept.clone());
        let tasks = Arc::clone(session.tasks());
        let read = blocking(&*tasks, RECORDINGS, move || recording_of(&*session, &source, &kept, true)).await;
        // the readings go on without it when the host has no thread to read it
        let mut recording = read.ok().flatten()?;
        if let Some((.., before)) = before
            && before.number == recording.number
        {
            // a card tells its length only, so its start would move by the time of a block
            recording.since = before.since;
        }
        self.recording = Some((at, runs, recording));
        Some(recording)
    }
}

/// The items of `all` as they come, each stream in its turn; it ends with the first that ends.
fn merged<T: Send + 'static>(mut all: Vec<ItemStream<T>>) -> ItemStream<T> {
    let mut turn = 0;
    item_stream(stream::poll_fn(move |cx| {
        let count = all.len();
        if count == 0 {
            return Poll::Ready(None);
        }
        for step in 0..count {
            let at = (turn + step) % count;
            if let Poll::Ready(item) = all[at].as_mut().poll_next(cx) {
                turn = (at + 1) % count;
                return Poll::Ready(item);
            }
        }
        Poll::Pending
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;

    #[test]
    fn a_stream_with_much_to_say_starves_no_other() {
        let many = |of: u8| -> ItemStream<u8> { item_stream(stream::repeat(of).map(Ok)) };
        let taken = merged(vec![many(1), many(2), many(3)]).take(6).map(|item| item.expect("no error"));
        assert_eq!(block_on(taken.collect::<Vec<_>>()), [1, 2, 3, 1, 2, 3]);
    }

    #[test]
    fn a_silent_stream_holds_no_other_up() {
        let silent: ItemStream<u8> = item_stream(stream::pending());
        let taken = merged(vec![silent, item_stream(stream::repeat(7).map(Ok))]).take(2);
        assert_eq!(block_on(taken.map(|item| item.expect("no error")).collect::<Vec<_>>()), [7, 7]);
    }

    #[test]
    fn the_session_says_whether_an_input_records_or_waits() {
        assert_eq!(stands(InputState::Listening, true, false), InputState::Recording);
        assert_eq!(stands(InputState::Closed, true, false), InputState::Recording);
        assert_eq!(stands(InputState::Absent, false, true), InputState::Waiting);
        // a source that waits is one of the recording, also once a device is under its role again
        for state in [InputState::Absent, InputState::Closed, InputState::Listening] {
            assert_eq!(stands(state, true, true), InputState::Waiting, "{state:?}");
        }
        assert_eq!(stands(InputState::Held, false, false), InputState::Held);
        assert_eq!(stands(InputState::Listening, false, false), InputState::Listening);
    }
}
