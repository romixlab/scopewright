//! The person's voice from a microphone, in step with the film.
//!
//! No card is open before [Voice::open] and none after the drop of the [Voice].
//!
//! A thread reads the card's stream into a bounded ring, [Kept]. Each block has its place on the card's own count of
//! frames, and [Clock] fits a line from that count to the PC's clock. [Voice::until] goes the other way: for each sample
//! of the film it asks the line which frame of the card was heard then, so nothing adds up over a long film.

mod clock;

use crate::limits::VOICE_QUEUED_MAX;
use clock::{Clock, seconds};
use eventfull_audio_in::{Block, Captured, EventOwned, Format, RefusalOwned, SampleKind};
use eventfull_export_video::SOUND_RATE;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use sw_devices::{SoundError, SoundStream, VoiceOpened, VoiceSource};
use sw_picture_api::video::ClipSpan;
use ww_si::units::{Frame, Sample};
use ww_si::{Count, Index, Millis, Nanos, Percent};

/// How long the reader waits for a block before it looks whether the voice is still wanted.
const READ_WAIT: Millis<u64> = Millis::new(20);
/// Longest wait for sound that is on its way from the card: a block, and what the system holds back.
const LATE_MAX: Millis<u64> = Millis::new(100);
/// The name of the thread that reads the card.
const THREAD: &str = "sw-video-voice";

/// The stretch of the voice over which a change of the fit is spread, so that nobody hears it. What is left of it at the end
/// of a call is spread over as long again.
const SPREAD: Duration = Duration::from_secs(1);
/// Seconds the fit may change by and still be spread; a larger change is a jump.
const SPREAD_CHANGE_MAX: f64 = 0.02;
/// Frames of the card after a moment that its sample is made from.
const REACH: f64 = 2.0;

/// A frame of the voice: left and right.
type Stereo = [f32; 2];

/// Why there is no voice.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceLost {
    /// The card did not open.
    Card(SoundError),
    /// The card went away.
    Gone,
}

impl core::fmt::Display for VoiceLost {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Card(error) => write!(f, "{error}"),
            Self::Gone => f.write_str("the microphone is gone"),
        }
    }
}

impl core::error::Error for VoiceLost {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Card(error) => Some(error),
            Self::Gone => None,
        }
    }
}

/// A microphone that is open for a film.
pub struct Voice {
    /// The card's stream; `None` where a recording has the card.
    hearing: Option<Hearing>,
    place: Place,
    /// Sound of the film before its last break that nobody asked for yet.
    rest: Vec<f32>,
    is_muted: bool,
}

impl Voice {
    /// Opens the card `key` of `source` and listens. The film's first moment is the one the card starts at, until
    /// [Self::go_on] says otherwise.
    ///
    /// # Errors
    ///
    /// [VoiceLost::Card] with why it did not open.
    pub fn open(source: &dyn VoiceSource, key: &str) -> Result<Self, VoiceLost> {
        let hearing = match source.open(key).map_err(VoiceLost::Card)? {
            VoiceOpened::Recorded => None,
            VoiceOpened::Stream(opened) => Some(Hearing::begin(opened.stream).map_err(refused)?),
        };
        Ok(Self {
            hearing,
            place: Place::default(),
            rest: Vec::new(),
            is_muted: false,
        })
    }

    /// Whether the voice is read from a recording of the project, as that has the card.
    pub fn is_recorded(&self) -> bool {
        self.hearing.is_none()
    }

    /// Makes the voice silence from now on, or heard again. What was said while it was muted is never heard.
    pub fn mute(&mut self, is_muted: bool) {
        self.is_muted = is_muted;
        if let Some(hearing) = &self.hearing {
            hearing.shared.kept().is_muted = is_muted;
        }
    }

    /// Whether it is muted.
    pub fn is_muted(&self) -> bool {
        self.is_muted
    }

    /// The loudest sample since the last call, against full scale, as the card gave it, also while the voice is muted.
    /// For a recorded voice silence: its lane has the level.
    ///
    /// # Errors
    ///
    /// [VoiceLost::Gone] once the card went away.
    pub fn level(&mut self) -> Result<Percent<u8>, VoiceLost> {
        let Some(hearing) = &self.hearing else { return Ok(Percent::new(0)) };
        if hearing.shared.is_gone() {
            return Err(VoiceLost::Gone);
        }
        let peak = core::mem::take(&mut hearing.shared.kept().peak);
        Ok(Percent::new((peak * 100.0).round().clamp(0.0, 100.0) as u8))
    }

    /// The film stands at its moment `at` now: at its first frame, or where it goes on after a break. What was heard
    /// before a first frame, and during a break, is not on the film.
    pub fn go_on(&mut self, at: ClipSpan) {
        let at = sample_at(at);
        if self.place.is_begun {
            let mut rest = self.render(at, Duration::ZERO);
            self.rest.append(&mut rest);
        }
        let now = self.hearing.as_mut().and_then(Hearing::skip);
        self.place.begin(at, now);
    }

    /// The voice up to the moment `until` of the film: 48 kHz, left and right by turns, stretched to the PC's clock.
    ///
    /// It has exactly the samples since the last call, silence where there is no voice: while muted, where the ring was
    /// full, for a recorded voice, and after the card went away, which [Self::level] tells. It waits a moment for sound
    /// that is still on its way, so it is for the thread that writes the film.
    ///
    /// # Errors
    ///
    /// None: a voice that is lost is silence of the right length.
    pub fn until(&mut self, until: ClipSpan) -> Result<Vec<f32>, VoiceLost> {
        let mut sound = core::mem::take(&mut self.rest);
        sound.append(&mut self.render(sample_at(until), Duration::from_millis(LATE_MAX.get())));
        Ok(sound)
    }

    /// The samples from the last one given up to `upto`, waiting at most `late_max` for those on their way.
    fn render(&mut self, upto: Index<Sample, u64>, late_max: Duration) -> Vec<f32> {
        self.place.is_begun = true;
        let count = upto.get().saturating_sub(self.place.written.get());
        if count == 0 {
            return Vec::new();
        }
        let path = self.hearing.as_mut().and_then(|hearing| hearing.gather(&self.place, Count::new(count), late_max));
        self.place.written = upto;
        self.place.next = path.as_ref().map(|path| path.at(Index::new(count)));
        match (&mut self.hearing, path) {
            (Some(hearing), Some(path)) => path.sound(&mut hearing.near),
            _ => vec![0.0; usize::try_from(count).unwrap_or(usize::MAX).saturating_mul(2)],
        }
    }
}

/// `refusal` of a card that opened and did not start.
fn refused(refusal: RefusalOwned) -> VoiceLost {
    VoiceLost::Card(SoundError::Refused(refusal))
}

/// The sample of the film at `at`: its nanoseconds times the rate, rounded down.
fn sample_at(at: ClipSpan) -> Index<Sample, u64> {
    let sample = u128::from(at.get()) * u128::from(SOUND_RATE) / 1_000_000_000;
    Index::new(u64::try_from(sample).unwrap_or(u64::MAX))
}

/// Where the film stands on the PC's clock.
#[derive(Default)]
struct Place {
    /// Whether the film has begun: a sample was asked for, or its first frame came.
    is_begun: bool,
    /// The next sample of the film.
    written: Index<Sample, u64>,
    /// A sample of the film and the host time it is heard at; without a time, that of the card's start.
    anchor: (Index<Sample, u64>, Option<Nanos<u64>>),
    /// The card's frame the next sample was to be made from, by the line before.
    next: Option<f64>,
}

impl Place {
    /// Has the film stand at its sample `at` at the host time `now`.
    fn begin(&mut self, at: Index<Sample, u64>, now: Option<Nanos<u64>>) {
        self.is_begun = true;
        self.written = self.written.max(at);
        self.anchor = (at, now);
        self.next = None;
    }

    /// The way through the card's frames for the next `count` samples; `None` before the card gave any.
    fn path(&self, kept: &Kept, count: Count<Sample, u64>) -> Option<Path> {
        let line = kept.clock.line()?;
        let (sample, host) = self.anchor;
        let host = host.or(kept.started).unwrap_or(line.first.1);
        let since = self.written.get().saturating_sub(sample.get()) as f64 / f64::from(SOUND_RATE);
        let from = line.frame(seconds(line.first.1, host) + since);
        let change = self.next.map_or(0.0, |next| next - from);
        let is_spread = change.abs() <= SPREAD_CHANGE_MAX * line.rate;
        Some(Path {
            from,
            step: line.rate / line.host_per_card / f64::from(SOUND_RATE),
            change: if is_spread { change } else { 0.0 },
            count,
        })
    }
}

/// The card's frames that the next samples of the film are made from.
struct Path {
    /// The first one's.
    from: f64,
    /// Frames of the card a sample.
    step: f64,
    /// How far the fit moved since the last sample: it fades over [SPREAD].
    change: f64,
    count: Count<Sample, u64>,
}

impl Path {
    /// The card's frame of sample `n` of the path.
    fn at(&self, n: Index<Sample, u64>) -> f64 {
        let n = n.get() as f64;
        let left = (1.0 - n / (SPREAD.as_secs_f64() * f64::from(SOUND_RATE))).max(0.0);
        self.from + n * self.step + self.change * left
    }

    /// The card's frame after the last one the path needs.
    fn end(&self) -> f64 {
        self.at(Index::new(self.count.get())) + self.step + REACH
    }

    /// The samples of the path out of `near`, left and right by turns; what lies before the path is dropped.
    fn sound(&self, near: &mut VecDeque<Piece>) -> Vec<f32> {
        // a card faster than the film: each sample is the mean of the frames it stands for
        let parts = self.step.round().max(1.0) as u32;
        let part = self.step / f64::from(parts);
        let first = part * f64::from(parts - 1) / 2.0;
        let mut sound = Vec::with_capacity(usize::try_from(self.count.get()).unwrap_or(0).saturating_mul(2));
        for n in 0..self.count.get() {
            let at = self.at(Index::new(n)) - first;
            while near.front().is_some_and(|piece| (piece.end().get() as f64) < at - REACH) {
                near.pop_front();
            }
            let mut sum: Stereo = [0.0; 2];
            for k in 0..parts {
                let [left, right] = between(near, at + part * f64::from(k));
                sum = [sum[0] + left, sum[1] + right];
            }
            sound.extend(sum.map(|side| side / parts as f32));
        }
        sound
    }
}

/// The voice at the card's frame `at`, which may lie between two: a cubic curve through the four around it.
fn between(near: &VecDeque<Piece>, at: f64) -> Stereo {
    let base = at.floor();
    let t = (at - base) as f32;
    let base = base as i64;
    let around = near.front().and_then(|piece| piece.four(base - 1));
    let [a, b, c, d] = around.unwrap_or_else(|| [base - 1, base, base + 1, base + 2].map(|frame| heard_at(near, frame)));
    let curve = |a: f32, b: f32, c: f32, d: f32| {
        let bend = (3.0 * (b - c) + d - a) * t;
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + bend))
    };
    [curve(a[0], b[0], c[0], d[0]), curve(a[1], b[1], c[1], d[1])]
}

/// The card's frame `frame`; silence where the card or the ring lost it.
fn heard_at(near: &VecDeque<Piece>, frame: i64) -> Stereo {
    let Ok(frame) = u64::try_from(frame) else { return [0.0; 2] };
    let piece = near.iter().find(|piece| frame < piece.end().get());
    piece.and_then(|piece| piece.get(frame)).copied().unwrap_or([0.0; 2])
}

/// Frames of the card one after the other.
struct Piece {
    first: Index<Frame, u64>,
    pcm: Vec<Stereo>,
}

impl Piece {
    /// The frame after its last one.
    fn end(&self) -> Index<Frame, u64> {
        Index::new(self.first.get().saturating_add(self.pcm.len() as u64))
    }

    fn get(&self, frame: u64) -> Option<&Stereo> {
        self.pcm.get(usize::try_from(frame.checked_sub(self.first.get())?).ok()?)
    }

    /// The four frames from `frame` on, where it has them all.
    fn four(&self, frame: i64) -> Option<[Stereo; 4]> {
        let from = u64::try_from(frame).ok()?.checked_sub(self.first.get())?;
        self.pcm.get(usize::try_from(from).ok()?..)?.first_chunk().copied()
    }
}

/// A card being heard: its thread's ring, and the pieces taken out of it.
struct Hearing {
    shared: Arc<Shared>,
    /// What the next samples are made from.
    near: VecDeque<Piece>,
}

impl Hearing {
    /// Starts `stream` and reads it on a thread of its own until the answer drops.
    fn begin(mut stream: SoundStream) -> Result<Self, RefusalOwned> {
        let format = stream.info().format;
        format.check().map_err(|why| RefusalOwned::InvalidFormat { why: why.to_string() })?;
        stream.start()?;
        let shared = Arc::new(Shared {
            kept: Mutex::new(Kept::new(format)),
            arrived: Condvar::new(),
            is_gone: AtomicBool::new(false),
            is_dropped: AtomicBool::new(false),
        });
        let reader = Reader(Arc::clone(&shared));
        let thread = std::thread::Builder::new().name(THREAD.to_owned());
        thread.spawn(move || reader.read(stream)).map_err(|e| RefusalOwned::Backend {
            call: "starting the thread that reads the microphone".to_owned(),
            code: e.raw_os_error().unwrap_or(0),
            text: e.to_string(),
        })?;
        Ok(Self { shared, near: VecDeque::new() })
    }

    /// Takes what the next `count` samples after `place` need out of the ring, waiting at most `late_max` for it, and
    /// says where they lie; `None` while the card gave nothing.
    fn gather(&mut self, place: &Place, count: Count<Sample, u64>, late_max: Duration) -> Option<Path> {
        let is_short = |kept: &mut Kept| {
            let path = place.path(kept, count);
            !self.shared.is_gone() && path.is_none_or(|path| (kept.clock.end.get() as f64) < path.end())
        };
        let waited = self.shared.arrived.wait_timeout_while(self.shared.kept(), late_max, is_short);
        let (mut kept, _late) = waited.unwrap_or_else(PoisonError::into_inner);
        let path = place.path(&kept, count)?;
        while let Some(piece) = kept.pieces.pop_front_if(|piece| (piece.first.get() as f64) < path.end()) {
            self.near.push_back(piece);
        }
        Some(path)
    }

    /// Drops what was heard so far; the host time now, `None` before the card gave anything.
    fn skip(&mut self) -> Option<Nanos<u64>> {
        self.near.clear();
        let mut kept = self.shared.kept();
        kept.pieces.clear();
        kept.now()
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        // not waited for: a window drops a voice too, and its thread closes the card within [READ_WAIT]
        self.shared.is_dropped.store(true, Ordering::Release);
    }
}

/// What the reader's thread and the film's share.
struct Shared {
    kept: Mutex<Kept>,
    /// Told after each block and at the end.
    arrived: Condvar,
    is_gone: AtomicBool,
    is_dropped: AtomicBool,
}

impl Shared {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        // a panic leaves at most one block of sound out
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_gone(&self) -> bool {
        self.is_gone.load(Ordering::Acquire)
    }
}

/// The thread that reads the card; however it ends, the voice is told.
struct Reader(Arc<Shared>);

impl Reader {
    /// Reads `stream` until it ends or nobody wants the voice any more, and closes it.
    fn read(self, mut stream: SoundStream) {
        while !self.0.is_dropped.load(Ordering::Acquire) {
            match stream.next(Duration::from_millis(READ_WAIT.get())) {
                Ok(None) => {}
                Ok(Some(Captured::Block(block))) => {
                    self.0.kept().take(&block);
                    self.0.arrived.notify_all();
                }
                Ok(Some(Captured::Event(EventOwned::Stopped { .. }))) | Err(_) => break,
                Ok(Some(Captured::Event(event))) => self.0.kept().note(&event),
            }
        }
        // a stream that refuses to stop is closed by its drop
        stream.stop().ok();
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.is_gone.store(true, Ordering::Release);
        self.0.arrived.notify_all();
    }
}

/// The voice as the card gave it, at most [VOICE_QUEUED_MAX] of it.
struct Kept {
    format: Format,
    clock: Clock,
    /// The host time the card started at.
    started: Option<Nanos<u64>>,
    /// How far the first block's position lies past its first frame, as the card told it.
    offset: Option<Count<Frame, u64>>,
    /// Whether the card gives each block's position and time at its end; known with the first block.
    is_stamped_at_end: Option<bool>,
    pieces: VecDeque<Piece>,
    /// When the last block was read, on the host's clock and here, and how long it is.
    newest: Option<(Nanos<u64>, Instant, Duration)>,
    /// The loudest sample since the level was asked for.
    peak: f32,
    is_muted: bool,
    /// Whether the voice was muted when the last block came: the next one began before that ended.
    was_muted: bool,
}

impl Kept {
    fn new(format: Format) -> Self {
        Self {
            format,
            clock: Clock::new(format.rate.get()),
            started: None,
            offset: None,
            is_stamped_at_end: None,
            pieces: VecDeque::new(),
            newest: None,
            peak: 0.0,
            is_muted: false,
            was_muted: false,
        }
    }

    /// Notes what `event` says about the times of the blocks after it.
    fn note(&mut self, event: &EventOwned) {
        match event {
            EventOwned::Started { at } => self.started = Some(*at),
            EventOwned::StartOffset { frames } => self.offset = Some(*frames),
            _ => {}
        }
    }

    /// Takes `block` into the ring, as far as there is room. What does not fit is left out, and its time counts.
    fn take(&mut self, block: &Block<'_>) {
        let mut pcm = stereo(block.samples.as_slice(), &self.format);
        if pcm.is_empty() {
            return;
        }
        let frames = Count::new(pcm.len() as u64);
        let is_at_end = *self.is_stamped_at_end.get_or_insert(self.offset == Some(frames));
        let length = Duration::from_secs_f64(pcm.len() as f64 / self.clock.rate);
        // without a time of the device, the one it was read at
        let read_at = if is_at_end {
            block.read_time
        } else {
            block.read_time.saturating_sub(Nanos::new(u64::try_from(length.as_nanos()).unwrap_or(u64::MAX)))
        };
        let host = if block.flags.timestamp_error {
            Err(read_at)
        } else {
            Ok(block.host_time)
        };
        let position = self.clock.place(block.position, host, length);
        let first = Index::new(if is_at_end {
            position.get().saturating_sub(frames.get())
        } else {
            position.get()
        });
        self.clock.end = Index::new(first.get().saturating_add(frames.get()));
        self.newest = Some((block.read_time, Instant::now(), length));
        self.peak = pcm.iter().flatten().fold(self.peak, |peak, sample| peak.max(sample.abs()));
        if self.is_muted || self.was_muted {
            pcm.fill([0.0; 2]);
        }
        self.was_muted = self.is_muted;
        pcm.truncate(usize::try_from(self.room().get()).unwrap_or(usize::MAX));
        if !pcm.is_empty() {
            self.pieces.push_back(Piece { first, pcm });
        }
    }

    /// How many more frames the ring takes.
    fn room(&self) -> Count<Frame, u64> {
        let frames_max = u64::from(self.format.rate.get()).saturating_mul(u64::from(VOICE_QUEUED_MAX.get())) / 1_000;
        let waiting: u64 = self.pieces.iter().map(|piece| piece.pcm.len() as u64).sum();
        Count::new(frames_max.saturating_sub(waiting))
    }

    /// The host time now, by the last block: at most a block after it was read.
    fn now(&self) -> Option<Nanos<u64>> {
        let (read, seen, length) = self.newest?;
        let since = seen.elapsed().min(length).as_nanos();
        Some(read.saturating_add(Nanos::new(u64::try_from(since).unwrap_or(0))))
    }
}

/// `bytes` in `format` as left and right: one channel sounds on both sides, and of many the first two are heard.
fn stereo(bytes: &[u8], format: &Format) -> Vec<Stereo> {
    let frames = bytes.chunks_exact(format.frame_bytes().max(1));
    let frame = |frame: &[u8]| {
        let mut channels = frame.chunks_exact(format.sample_bytes().max(1)).map(|bytes| sample(bytes, format.kind));
        let left = channels.next().unwrap_or(0.0);
        [left, channels.next().unwrap_or(left)]
    };
    frames.map(frame).collect()
}

/// One sample of a card, 1 at full scale; silence for what is no number.
fn sample(bytes: &[u8], kind: SampleKind) -> f32 {
    let whole = |bytes: [u8; 4]| (f64::from(i32::from_le_bytes(bytes)) / f64::from(1_u32 << 31)) as f32;
    let sample = match (kind, bytes) {
        (SampleKind::Float, &[a, b, c, d]) => f32::from_le_bytes([a, b, c, d]),
        (SampleKind::Float, &[a, b, c, d, e, f, g, h]) => f64::from_le_bytes([a, b, c, d, e, f, g, h]) as f32,
        (SampleKind::Int, &[a]) => whole([0, 0, 0, a]),
        (SampleKind::Int, &[a, b]) => whole([0, 0, a, b]),
        (SampleKind::Int, &[a, b, c]) => whole([0, a, b, c]),
        (SampleKind::Int, &([a, b, c, d] | [_, _, _, _, a, b, c, d])) => whole([a, b, c, d]),
        _ => 0.0,
    };
    if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 }
}
