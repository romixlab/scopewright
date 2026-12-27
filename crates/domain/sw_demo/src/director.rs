//! The loop's director: its clock, the scene it shows, and the store that scene records into.

use crate::ahead::Ahead;
use crate::bits::WORD_SAMPLES;
use crate::creep::{SETTLE, creep_from};
use crate::pen;
use crate::scene::{BITS_RECORDING, Bits, Can, Lane, Pwm, RECORDING, Scene, Sound, XyPair};
use crate::zoom::{self, ZOOM};
use sw_capture::eventfull_store::StoreError;
use sw_capture::{CaptureError, Captures, Tick, TickSpan};
use sw_sound::SoundError;
use ww_si::Micros;
use ww_snapshots::Resolver;

/// How long scene 1, bits, shows: the word records for 6.1 s, then the view holds the whole word, creeping back.
pub(crate) const BITS: Micros<u32> = Micros::new(9_000_000);

/// How long the camera creeps back from the whole word before scene 2 dives into it.
pub(crate) const WORD_HOLDS: Micros<u32> = Micros::new(BITS.get() - BITS_RECORDING.get() - SETTLE.get());

/// How long before scene 1 ends the view marks the column scene 2 dives into.
pub(crate) const MARK: Micros<u32> = Micros::new(1_500_000);

/// When scene 2's first dive arrives, into scene 2: the mark has grown to fill the view and goes.
pub(crate) const MARK_END: Micros<u32> = Micros::new(2_400_000);

/// When scene 3, sound, begins in a store of its own: scenes 1 and 2 share one.
pub(crate) const SOUND_START: Micros<u32> = Micros::new(BITS.get() + ZOOM.get());

/// How long scene 3 shows: the sound records for 6 s, its spectrogram paints the word in 2 s, then holds.
const SOUND: Micros<u32> = Micros::new(12_000_000);

/// When scene 4, PWM to XY, begins in a store of its own.
pub(crate) const PWM_START: Micros<u32> = Micros::new(SOUND_START.get() + SOUND.get());

/// How long scene 4 shows: the pen draws for 8 s, the view zooms into the PWM in 2 s, then holds with the whole word.
const PWM: Micros<u32> = Micros::new(13_000_000);

/// When scene 5, CAN, begins in a store of its own.
pub(crate) const CAN_START: Micros<u32> = Micros::new(PWM_START.get() + PWM.get());

/// How long scene 5 shows: the frames record for 6 s and hold 2 s, then the filter lanes fold into the heat map,
/// which holds.
const CAN: Micros<u32> = Micros::new(15_000_000);

/// How long the scenes show, before the rest.
pub(crate) const SCENES: Micros<u32> = Micros::new(CAN_START.get() + CAN.get());

/// How long the plain start page shows before the loop starts again.
const REST: Micros<u32> = Micros::new(3_000_000);

/// How long the loop lasts, every scene and the rest.
pub const LOOP: Micros<u32> = Micros::new(60_000_000);

/// The most the loop moves on in one step: a frame late by more, such as after the window was hidden, does not skip
/// a scene.
pub const STEP_MAX: Micros<u32> = Micros::new(100_000);

const _: () = assert!(SCENES.get() + REST.get() == LOOP.get(), "the loop is its scenes and the rest");

/// The loop could not write its scene.
#[derive(Debug)]
#[non_exhaustive]
pub enum DemoError {
    /// The demo's store, its run or its track could not be made.
    Capture(CaptureError),
    /// The store refused the scene's samples.
    Store(StoreError),
    /// The sound's spectrogram could not be computed.
    Sound(SoundError),
    /// A filter lane of the CAN frames could not be written.
    Filter(eventfull_filter::Error),
    /// The heat map of the CAN frames could not be counted.
    HeatMap(eventfull_histogram::Error),
    /// The OS gave no thread to make the next scene on.
    Thread(std::io::Error),
}

impl core::fmt::Display for DemoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Capture(_) => f.write_str("the demo's capture failed"),
            Self::Store(_) => f.write_str("the demo's store refused its samples"),
            Self::Sound(_) => f.write_str("the demo's spectrogram failed"),
            Self::Filter(_) => f.write_str("the demo's filter lane failed"),
            Self::HeatMap(_) => f.write_str("the demo's heat map failed"),
            Self::Thread(_) => f.write_str("the demo got no thread for its next scene"),
        }
    }
}

impl core::error::Error for DemoError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Capture(e) => Some(e),
            Self::Store(e) => Some(e),
            Self::Sound(e) => Some(e),
            Self::Filter(e) => Some(e),
            Self::HeatMap(e) => Some(e),
            Self::Thread(e) => Some(e),
        }
    }
}

impl From<CaptureError> for DemoError {
    fn from(e: CaptureError) -> Self {
        Self::Capture(e)
    }
}

impl From<StoreError> for DemoError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<SoundError> for DemoError {
    fn from(e: SoundError) -> Self {
        Self::Sound(e)
    }
}

impl From<eventfull_filter::Error> for DemoError {
    fn from(e: eventfull_filter::Error) -> Self {
        Self::Filter(e)
    }
}

impl From<eventfull_histogram::Error> for DemoError {
    fn from(e: eventfull_histogram::Error) -> Self {
        Self::HeatMap(e)
    }
}

/// How the view shows the scene now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Camera {
    /// It follows the scene's time, as while a device records.
    Follow,
    /// It glides to fit this span: what the scene recorded.
    Fit(TickSpan),
    /// It shows this span now: the director moves it each step, so it holds while the loop does.
    Show(TickSpan),
}

/// Plays the loop: moved on by [Director::advance], it begins each scene in a store of its own, writes what it records
/// up to the loop's time, and drops the store as the scene ends. The same steps write the same samples, whatever the
/// host.
#[derive(Default)]
pub struct Director {
    /// Time into the loop.
    at: Micros<u32>,
    /// The scene shown; none at rest.
    scene: Option<Scene>,
    /// The scene after the one shown and when it begins, into the loop.
    next: Option<(Micros<u32>, Ahead<Scene>)>,
    /// When the scene shown began, into the loop.
    start: Micros<u32>,
    /// Scenes begun since the director was made: one more is another store.
    begun: u64,
    /// What finds the API snapshots the bundle of a scene's items leaves out: the CAN frames' identifiers need them.
    snapshots: Option<&'static Resolver>,
}

impl Director {
    /// A director at the loop's start, before its first step, whose scenes read their items' fields with `snapshots`:
    /// without, scene 5's filters refuse the frames.
    pub fn new(snapshots: Option<&'static Resolver>) -> Self {
        Self { snapshots, ..Self::default() }
    }

    /// Moves the loop on by `by`, at most [STEP_MAX]: begins the scene due, writes what it records, and drops a scene
    /// that ended.
    ///
    /// # Errors
    ///
    /// [DemoError] when the scene's store refuses its track or its samples; the loop's time moved on all the same.
    pub fn advance(&mut self, by: Micros<u32>) -> Result<(), DemoError> {
        // Below LOOP plus STEP_MAX, far from u32's end.
        self.at = Micros::new(self.at.get() + by.min(STEP_MAX).get());
        if self.at >= LOOP {
            self.at = Micros::new(self.at.get() - LOOP.get());
            self.scene = None;
        }
        let start = start_of(self.at);
        if self.scene.is_some() && start != Some(self.start) {
            self.scene = None;
        }
        let Some(start) = start else { return Ok(()) };
        if self.scene.is_none() {
            self.scene = Some(self.due(start)?);
            self.start = start;
            self.begun += 1;
        }
        let into = self.scene_time();
        match &mut self.scene {
            Some(scene) => scene.record(into),
            None => Ok(()),
        }
    }

    /// The scene that begins at `start` into the loop, made ahead while the one before showed, or now for the first; the
    /// one after it starts being made.
    fn due(&mut self, start: Micros<u32>) -> Result<Scene, DemoError> {
        let snapshots = self.snapshots;
        let scene = match self.next.take() {
            Some((at, ahead)) if at == start => ahead.take()?,
            _ => begin(start, snapshots)?,
        };
        let after = start_after(start);
        self.next = Some((after, Ahead::start(move || begin(after, snapshots))?));
        Ok(scene)
    }

    /// The store of the scene shown; none at rest, when the start page shows plain.
    pub fn captures(&self) -> Option<&Captures> {
        Some(self.scene.as_ref()?.captures())
    }

    /// The lanes of the scene shown, top to bottom; none at rest.
    pub fn lanes(&self) -> Vec<Lane> {
        self.scene.as_ref().map_or_else(Vec::new, Scene::lanes)
    }

    /// Scenes begun so far: a reader of [Self::captures] reads it again when this moves.
    pub fn begun(&self) -> u64 {
        self.begun
    }

    /// Time into the loop.
    pub fn at(&self) -> Micros<u32> {
        self.at
    }

    /// Time into the scene shown.
    fn scene_time(&self) -> Micros<u32> {
        Micros::new(self.at.get().saturating_sub(self.start.get()))
    }

    /// The scene's time now, on its store's clock, one tick a nanosecond.
    pub fn now(&self) -> Tick {
        Tick(i64::from(self.scene_time().get()) * 1_000)
    }

    /// Where the scene's run reaches now, on its store's clock: its time, up to the end of what it records. A lane
    /// holds its last value up to here, so past the recording it must not follow the scene's time.
    pub fn run_end(&self) -> Tick {
        let recorded = self.scene.as_ref().map_or(self.scene_time(), |scene| self.scene_time().min(scene.records_for()));
        Tick(i64::from(recorded.get()) * 1_000)
    }

    /// How the view shows the scene now: following while the word records, then fitting it whole, then diving into
    /// it in scene 2; following the sound as it records, then fitting it whole while its spectrogram paints; following
    /// the PWM as it records, then zooming into a few of its periods; following the CAN frames as they record, then
    /// fitting them whole. Where it would hold it creeps back, so the picture never stands still.
    pub fn camera(&self) -> Camera {
        match &self.scene {
            Some(Scene::Bits(_)) if self.at >= BITS => Camera::Show(zoom::span_at(Micros::new(self.at.get() - BITS.get()))),
            Some(Scene::Bits(bits)) if bits.written().get() == WORD_SAMPLES.get() => self.fitted(zoom::word_span(), BITS_RECORDING),
            Some(Scene::Sound(_)) if self.scene_time() >= RECORDING => self.fitted(Sound::span(), RECORDING),
            Some(Scene::Pwm(_)) => Pwm::span_at(self.scene_time()).map_or(Camera::Follow, Camera::Show),
            Some(Scene::Can(can)) if !can.recording() => self.fitted(Can::span(), crate::can::RECORDING),
            _ => Camera::Follow,
        }
    }

    /// The view of `span`, what the scene recorded until `recorded` into it: a glide to it, then the creep back.
    fn fitted(&self, span: TickSpan, recorded: Micros<u32>) -> Camera {
        match self.scene_time().get().checked_sub(recorded.get() + SETTLE.get()) {
            Some(after) => Camera::Show(creep_from(span, Micros::new(after))),
            None => Camera::Fit(span),
        }
    }

    /// The span the view marks now: the column scene 2 dives into, from shortly before scene 1 ends until the first
    /// dive arrives.
    pub fn mark(&self) -> Option<TickSpan> {
        let marked = self.at.get() + MARK.get() >= BITS.get() && self.at.get() < BITS.get() + MARK_END.get();
        (matches!(self.scene, Some(Scene::Bits(_))) && marked).then(zoom::target_span)
    }

    /// The two series the scene draws against each other in an XY view beside the timeline: scene 4's filtered
    /// outputs, while it shows.
    pub fn xy(&self) -> Option<XyPair> {
        let Some(Scene::Pwm(pwm)) = &self.scene else { return None };
        let (min, max) = pen::duty_box();
        Some(XyPair {
            run: pwm.run,
            x: pwm.tracks[1],
            y: pwm.tracks[3],
            min,
            max,
            growing: pwm.recording(),
        })
    }
}

/// The scene that begins at `start` into the loop, in a store of its own, reading items with `snapshots`.
fn begin(start: Micros<u32>, snapshots: Option<&'static Resolver>) -> Result<Scene, DemoError> {
    Ok(match start {
        start if start == SOUND_START => Scene::Sound(Sound::begin()?),
        start if start == PWM_START => Scene::Pwm(Pwm::begin()?),
        start if start == CAN_START => Scene::Can(Can::begin(snapshots)?),
        _ => Scene::Bits(Bits::begin()?),
    })
}

/// When the scene after the one that began at `start` begins, into the loop: after the last, the first again.
fn start_after(start: Micros<u32>) -> Micros<u32> {
    match start {
        start if start == SOUND_START => PWM_START,
        start if start == PWM_START => CAN_START,
        start if start == CAN_START => Micros::new(0),
        _ => SOUND_START,
    }
}

/// When the scene due at `at` into the loop began; none at rest.
fn start_of(at: Micros<u32>) -> Option<Micros<u32>> {
    match at {
        at if at < SOUND_START => Some(Micros::new(0)),
        at if at < PWM_START => Some(SOUND_START),
        at if at < CAN_START => Some(PWM_START),
        at if at < SCENES => Some(CAN_START),
        _ => None,
    }
}
