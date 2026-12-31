//! A camera that is open, on a thread of its own, which its preview and its recording share.

use crate::pc::Pc;
use crate::place::Place;
use crate::seats::{CameraPicture, Seat, Seats, Told, Wants};
use crate::{Leave, choose, words};
use eventfull_camera_in::{
    CameraOwned, CameraStream, Captured, EventOwned, FrameMark, ProbeOwned, RefusalOwned, SourceOwned, StopCauseOwned,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_camera_api::{CameraSetUp, CameraState};
use sw_camera_take::{CameraTake, CameraTakeError, Codec, Onto, Shift, Tally};
use sw_capture::{RunId, Tick};
use sw_take::{Asked, TRY_AFTER, keep, longer};
use ww_si::{Bytes, Count, Nanos};

/// Longest wait for a frame: a stop is heard this often.
const NEXT_WITHIN: Duration = Duration::from_millis(100);
/// How often the room on the disk is looked at, by the time of the frames.
const LOOK_AFTER: Nanos<u64> = Nanos::new(1_000_000_000);
/// Most events kept that come before the first frame.
const EARLY_MAX: usize = 16;
/// The name of the thread of a camera.
const THREAD: &str = "sw-camera";
/// What the recording keeps of the camera's delay.
const NOTE: &str = "The light was seen up to 100 ms earlier than each frame says; this camera's delay is not measured.";

/// Whether the disk has the space left that the setting `data.keep_free` keeps.
pub type Room = Arc<dyn Fn() -> bool + Send + Sync>;

/// A camera that was opened and does not stream yet.
pub(crate) struct Opened {
    pub(crate) probe: ProbeOwned,
    pub(crate) stream: Box<dyn CameraStream + Send>,
}

/// What a camera has: opens it for a moment, which takes a leave.
///
/// # Errors
///
/// Why it does not open, in words.
pub(crate) fn probed(pc: &dyn Pc, _leave: &Leave, id: &str) -> Result<ProbeOwned, String> {
    pc.probe(id).map_err(|refusal| words::refused(&refusal))
}

/// Opens the camera `id` as `set_up` says. Beside [probed] the only way to an open camera; both take a leave.
///
/// # Errors
///
/// Why it does not open, in words.
pub(crate) fn opened(pc: &dyn Pc, leave: &Leave, (id, set_up): (&str, &CameraSetUp)) -> Result<Opened, String> {
    let probe = probed(pc, leave, id)?;
    let ask = choose::ask(&probe.offers, set_up)?;
    for (control, setting) in choose::settings(&probe.controls, set_up)? {
        pc.set_control(id, control, &setting).map_err(|refusal| words::refused(&refusal))?;
    }
    let stream = pc.open(id, ask).map_err(|refusal| words::refused(&refusal))?;
    Ok(Opened { probe, stream })
}

/// The recording of a camera, over each of its runs.
pub(crate) struct Recording {
    place: Box<dyn Place>,
    asked: Asked,
    room: Room,
    /// Lets the camera be opened again after an unplug: the same recording goes on.
    leave: Leave,
    /// The time on the clock of the place just before the camera started; `None` where it streamed already.
    before: Option<Tick>,
    /// The run that is written, once the first frame came.
    take: Option<CameraTake>,
    /// What came before it.
    early: Vec<EventOwned>,
    /// When the room on the disk was looked at, by the time of the frames.
    looked: Option<Nanos<u64>>,
    tally: Tally,
    /// The last run that ended.
    last: Option<RunId>,
}

impl Recording {
    /// A recording into `place` that runs until it is `asked` to stop.
    pub(crate) fn new(place: Box<dyn Place>, asked: Asked, (room, leave): (Room, Leave)) -> Self {
        place.goes_on();
        Self {
            place,
            asked,
            room,
            leave,
            before: None,
            take: None,
            early: Vec::new(),
            looked: None,
            tally: Tally::default(),
            last: None,
        }
    }

    /// Notes the time: the camera starts right after it.
    pub(crate) fn starts(&mut self) {
        self.before = Some(self.place.now());
    }

    /// Writes a frame of the camera that `source` and `began` tell of.
    ///
    /// # Errors
    ///
    /// Why the recording cannot go on, in words.
    fn frame(&mut self, (camera, mark): (&Camera, &FrameMark), bytes: &[u8]) -> Result<(), String> {
        let time = mark.time();
        if self.looked.is_none_or(|looked| time.get().saturating_sub(looked.get()) >= LOOK_AFTER.get()) {
            self.looked = Some(time);
            if !(self.room)() {
                return Err(words::NO_ROOM.to_owned());
            }
        }
        self.written((camera, mark), bytes)
            .map_err(|error| format!("The recording of the camera ended: {error}."))
    }

    fn written(&mut self, (camera, mark): (&Camera, &FrameMark), bytes: &[u8]) -> Result<(), CameraTakeError> {
        if self.take.is_none() {
            let mut take = self.begun(camera, mark)?;
            take.event(&EventOwned::Started { at: camera.started }, false)?;
            for event in self.early.drain(..) {
                take.event(&event, false)?;
            }
            self.take = Some(take);
        }
        if let Some(take) = &mut self.take {
            take.frame(mark, bytes)?;
            self.place.show(take.run());
        }
        self.tally.frames = Count::new(self.tally.frames.get().saturating_add(1));
        Ok(())
    }

    /// Begins the run with the first frame, whose arrival bounds where the frames' clock stands.
    fn begun(&self, camera: &Camera, mark: &FrameMark) -> Result<CameraTake, CameraTakeError> {
        let now = self.place.now();
        let since = i64::try_from(camera.began.elapsed().as_nanos()).unwrap_or(i64::MAX);
        let before = self.before.unwrap_or(Tick(now.0.saturating_sub(since)));
        let shift = Shift::of((before, camera.started), (now, mark.arrival)).ok_or(CameraTakeError::Time)?;
        let onto = Onto {
            captures: self.place.captures(),
            nonce: self.place.nonce(),
            clock: self.place.clock(),
            name: &camera.source.camera.name,
            role: &camera.role,
        };
        let mut source = camera.source.clone();
        source.note = format!("{NOTE} Its clock is known to {} ms.", shift.error().get() as f64 / 1e6);
        CameraTake::begin(onto, &source, (shift, mark))
    }

    /// Writes what happened to the stream.
    fn event(&mut self, event: &EventOwned) -> Result<(), String> {
        let is_missing = self.tally.hear(event);
        match &mut self.take {
            Some(take) => take
                .event(event, is_missing)
                .map_err(|error| format!("The recording of the camera ended: {error}.")),
            None => {
                keep(&mut self.early, event.clone(), EARLY_MAX);
                Ok(())
            }
        }
    }

    /// Closes the run that is written and puts it on the tape.
    fn close(&mut self) -> Result<(), String> {
        self.before = None;
        self.early.clear();
        self.looked = None;
        let finished = self.take.take().map(CameraTake::finish).transpose();
        let wrote = finished.map(Option::flatten);
        let told = wrote.as_ref().ok().copied().flatten();
        self.last = told.map(|finished| finished.run).or(self.last);
        self.place.put(told.map(|finished| (finished.run, finished.span)));
        wrote.map(drop).map_err(|error| format!("The end of the camera's recording is missing: {error}."))
    }
}

/// What the thread knows of the camera it reads.
struct Camera {
    /// The role of its source.
    role: String,
    /// What the recording keeps of it.
    source: SourceOwned,
    codec: Option<Codec>,
    /// When the stream started, by the clock of its frames.
    started: Nanos<u64>,
    /// The same, by the app's.
    began: Instant,
}

/// What of its bytes a camera sends within a second.
#[derive(Default)]
struct Second {
    since: Option<Nanos<u64>>,
    bytes: u64,
}

impl Second {
    /// Counts a frame at `time`; what a second takes, once one is over.
    fn count(&mut self, time: Nanos<u64>, bytes: usize) -> Option<Bytes<u64>> {
        let since = *self.since.get_or_insert(time);
        let past = time.get().saturating_sub(since.get());
        let whole = (past >= LOOK_AFTER.get()).then(|| {
            let taken = u128::from(self.bytes) * u128::from(LOOK_AFTER.get()) / u128::from(past);
            *self = Self { since: Some(time), bytes: 0 };
            Bytes::new(u64::try_from(taken).unwrap_or(u64::MAX))
        });
        self.bytes = self.bytes.saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
        whole
    }
}

/// How a stream ended.
enum End {
    /// Nobody wants the camera any more.
    Unwanted,
    /// The camera ended it.
    Lost(StopCauseOwned),
    /// A call refused.
    Refused(RefusalOwned),
}

/// The thread of a camera.
pub(crate) struct Runner {
    pub(crate) pc: Arc<dyn Pc>,
    pub(crate) seats: Arc<Seats>,
    pub(crate) role: String,
    pub(crate) id: String,
    pub(crate) set_up: CameraSetUp,
}

impl Runner {
    /// Reads `opened` on a thread from now on, for what `wants` says.
    ///
    /// # Errors
    ///
    /// The camera does not start, or no thread is left, in words.
    pub(crate) fn begin(self, opened: Opened, mut wants: Wants) -> Result<(), String> {
        let Opened { probe, mut stream } = opened;
        if let Some(recording) = &mut wants.recording {
            recording.starts();
        }
        let began = Instant::now();
        stream.start().map_err(|refusal| words::refused(&refusal))?;
        let format = choose::told(&stream.info().format);
        let seats = Arc::clone(&self.seats);
        let role = self.role.clone();
        let reading = self.reading((stream, began), probe.camera.clone(), wants.recording.take());
        let previews = wants.previews;
        // told before the thread looks for what is wanted
        seats.with(&role, |seat| {
            seat.name = probe.camera.name;
            seat.offers = probe.offers;
            seat.controls = Some(probe.controls);
            seat.wants = Some(Wants { previews, recording: None });
            seat.told = Told {
                state: Some(CameraState::Open),
                format,
                second: seat.told.second,
                tally: seat.told.tally,
                ..Told::default()
            };
        });
        let spawned = std::thread::Builder::new().name(THREAD.to_owned()).spawn(move || reading.run());
        spawned.map(drop).map_err(|error| {
            seats.with(&role, |seat| {
                seat.wants = None;
                seat.told.state = None;
            });
            format!("No thread is left for the camera: {error}.")
        })
    }

    fn reading(
        self,
        (stream, began): (Box<dyn CameraStream + Send>, Instant),
        camera: CameraOwned,
        recording: Option<Recording>,
    ) -> Reading {
        let source = SourceOwned::new(camera, stream.info().clone(), stream.controls().to_vec(), NOTE);
        let camera = Camera {
            role: self.role.clone(),
            codec: Codec::of(source.stream.format.pixels),
            source,
            started: Nanos::new(0),
            began,
        };
        Reading {
            of: self,
            stream: Some(stream),
            heard: Heard { camera, recording, previews: false, second: Second::default() },
        }
    }
}

/// What the thread makes of what it hears.
struct Heard {
    camera: Camera,
    recording: Option<Recording>,
    previews: bool,
    second: Second,
}

/// A camera as its thread reads it.
struct Reading {
    of: Runner,
    /// `None` while the camera is away.
    stream: Option<Box<dyn CameraStream + Send>>,
    heard: Heard,
}

impl Reading {
    fn run(mut self) {
        loop {
            let end = self.read();
            // closed before anything is told: the light of the camera is off then
            if let Some(mut stream) = self.stream.take() {
                stream.stop().ok();
            }
            if !self.goes_on(end) {
                break;
            }
        }
        let seats = Arc::clone(&self.of.seats);
        let late = seats.with(&self.of.role, |seat| {
            seat.told.state = None;
            seat.told.rate_now = None;
            seat.told.is_dark = false;
            seat.picture = None;
            seat.wants.take().and_then(|wants| wants.recording)
        });
        // a recording that was asked for as the camera ended by itself records nothing
        self.heard.recording = late.flatten();
        self.heard.end(&seats, None);
        seats.settled(&self.of.role, |_| {});
    }

    /// Reads frames until the stream ends or nobody wants them.
    fn read(&mut self) -> End {
        loop {
            if !self.heeds() {
                return End::Unwanted;
            }
            let Some(stream) = &mut self.stream else { return End::Unwanted };
            match stream.next(NEXT_WITHIN) {
                Ok(None) => {}
                Ok(Some(Captured::Frame { mark, bytes })) => self.heard.frame(&self.of.seats, &mark, bytes),
                Ok(Some(Captured::Event(EventOwned::Stopped { cause }))) => return End::Lost(cause),
                Ok(Some(Captured::Event(event))) => self.heard.event(&self.of.seats, &event),
                Err(refusal) => return End::Refused(refusal),
            }
        }
    }

    /// Takes up what is wanted now, and ends the recording once it was asked to. False once nothing is wanted: the camera is
    /// closing then, and others wait for it.
    fn heeds(&mut self) -> bool {
        if self.heard.recording.as_ref().is_some_and(|recording| recording.asked.to_stop()) {
            self.heard.end(&self.of.seats, None);
        }
        let heard = &mut self.heard;
        let wanted = self.of.seats.with(&self.of.role, |seat| {
            let wants = seat.wants.as_mut()?;
            heard.previews = wants.previews;
            if heard.recording.is_none() {
                heard.recording = wants.recording.take();
            }
            let records = heard.recording.is_some();
            if !records && !heard.previews {
                seat.is_moving = true;
                return None;
            }
            if !heard.previews {
                seat.picture = None;
            }
            seat.told.state = Some(if records { CameraState::Recording } else { CameraState::Open });
            Some(())
        });
        wanted.flatten().is_some()
    }

    /// Whether the thread reads on after `end`, the stream closed: the recording of an unplugged camera waits for it.
    fn goes_on(&mut self, end: End) -> bool {
        let (why, waits) = match end {
            End::Unwanted => return false,
            End::Lost(StopCauseOwned::Caller) => return false,
            End::Lost(StopCauseOwned::Unplugged) => ("The camera was unplugged.".to_owned(), true),
            End::Lost(StopCauseOwned::FormatChanged) => ("The camera changed the size of its picture.".to_owned(), true),
            End::Lost(StopCauseOwned::Failed { call, code }) => (format!("The camera failed: {call} ({code})."), false),
            End::Lost(StopCauseOwned::Unknown(_)) => ("The camera ended by itself.".to_owned(), false),
            End::Refused(refusal) => (words::refused(&refusal), false),
        };
        let recording = self.heard.recording.as_mut().filter(|_| waits);
        let goes_on = recording.is_some_and(|recording| {
            // a run that does not close whole still holds what was sealed
            recording.close().is_ok() && recording.place.may_go_on()
        });
        if goes_on && self.waits(&why) {
            return true;
        }
        self.closing(&why);
        self.heard.end(&self.of.seats, Some(why));
        false
    }

    /// Has other callers wait until the camera is closed, `why` told.
    fn closing(&self, why: &str) {
        self.of.seats.with(&self.of.role, |seat| {
            seat.is_moving = true;
            seat.told.why = Some(why.to_owned());
        });
    }

    /// Waits for the camera and opens it again; false once its recording was stopped, or does not wait any more.
    fn waits(&mut self, why: &str) -> bool {
        let Some(recording) = &self.heard.recording else { return false };
        let awaited = recording.place.wait(recording.last);
        self.of.seats.with(&self.of.role, |seat| {
            seat.told.state = Some(CameraState::Waiting);
            seat.told.why = Some(why.to_owned());
            seat.picture = None;
        });
        let mut pause = TRY_AFTER;
        let back = loop {
            if !self.pauses(Duration::from_nanos(pause.get().unsigned_abs())) {
                break false;
            }
            if !self.is_back() {
                pause = TRY_AFTER;
                continue;
            }
            match self.reopened() {
                Ok(()) => break true,
                Err(why) => {
                    self.of.seats.with(&self.of.role, |seat| seat.told.why = Some(why));
                    pause = longer(pause);
                }
            }
        };
        drop(awaited);
        back
    }

    /// Sleeps for `pause`; false as soon as the recording is not to wait any more.
    fn pauses(&self, pause: Duration) -> bool {
        let until = Instant::now() + pause;
        loop {
            let still = |recording: &Recording| !recording.asked.to_stop() && recording.place.may_go_on();
            if !self.heard.recording.as_ref().is_some_and(still) {
                return false;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(NEXT_WITHIN));
        }
    }

    /// Whether the camera is plugged in again and free. It opens none.
    fn is_back(&self) -> bool {
        let listed = self.of.pc.cameras().unwrap_or_default();
        let camera = listed.iter().find(|listed| listed.camera.id == self.of.id);
        camera.is_some_and(|listed| words::hindered(listed).is_none())
    }

    /// Opens the camera again for the recording that waits, by the leave that recording has.
    fn reopened(&mut self) -> Result<(), String> {
        let recording = self.heard.recording.as_mut().ok_or("The recording ended.")?;
        let of = &self.of;
        let Opened { probe, mut stream } = opened(&*of.pc, &recording.leave, (&of.id, &of.set_up))?;
        recording.place = recording.place.again().ok_or("The project closed.")?;
        recording.starts();
        let began = Instant::now();
        stream.start().map_err(|refusal| words::refused(&refusal))?;
        let format = choose::told(&stream.info().format);
        let camera = &mut self.heard.camera;
        camera.source = SourceOwned::new(probe.camera, stream.info().clone(), stream.controls().to_vec(), NOTE);
        camera.codec = Codec::of(camera.source.stream.format.pixels);
        camera.began = began;
        self.heard.second = Second::default();
        self.stream = Some(stream);
        of.seats.with(&of.role, |seat| {
            seat.told.why = None;
            seat.told.format = format;
            seat.told.state = Some(CameraState::Recording);
        });
        Ok(())
    }
}

impl Heard {
    /// Shows and records a frame.
    fn frame(&mut self, seats: &Seats, mark: &FrameMark, bytes: &[u8]) {
        let written = self.recording.as_mut().map(|recording| recording.frame((&self.camera, mark), bytes));
        let second = self.second.count(mark.time(), bytes.len());
        let tally = self.recording.as_ref().map(|recording| recording.tally);
        let shows = self.previews && self.camera.codec == Some(Codec::Jpeg);
        let picture = shows.then(|| CameraPicture { number: mark.number, jpeg: Arc::from(bytes) });
        seats.with(&self.camera.role, |seat| {
            let told = &mut seat.told;
            told.second = second.or(told.second);
            told.tally = tally.unwrap_or(told.tally);
            seat.picture = picture.or(seat.picture.take()).filter(|_| self.previews);
        });
        if let Some(Err(why)) = written {
            self.end(seats, Some(why));
        }
    }

    /// Hears what happened to the stream.
    fn event(&mut self, seats: &Seats, event: &EventOwned) {
        if let EventOwned::Started { at } = event {
            // the run begins with it
            self.camera.started = *at;
            return;
        }
        let written = self.recording.as_mut().map(|recording| recording.event(event));
        let tally = self.recording.as_ref().map(|recording| recording.tally);
        seats.with(&self.camera.role, |seat| {
            seat.told.tally = tally.unwrap_or(seat.told.tally);
            if let EventOwned::RateChanged { measured, dark, .. } = event {
                seat.told.rate_now = Some(choose::rate(*measured));
                seat.told.is_dark = *dark;
            }
        });
        if let Some(Err(why)) = written {
            self.end(seats, Some(why));
        }
    }

    /// Ends the recording, by itself where there is a `why`; the preview goes on.
    fn end(&mut self, seats: &Seats, why: Option<String>) {
        let Some(mut recording) = self.recording.take() else { return };
        let closed = recording.close().err();
        let told = why.or(closed);
        seats.with(&self.camera.role, |seat: &mut Seat| {
            seat.told.tally = recording.tally;
            seat.told.why = told.or(seat.told.why.take());
        });
        let Recording { place, asked, .. } = recording;
        // said before the recording of the source ends, which waits for this
        drop(asked);
        place.ended();
    }
}
