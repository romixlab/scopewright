//! The loop's director: its clock, the scene it shows, and the store that scene records into.

use crate::bits::WORD_SAMPLES;
use crate::scene::Scene;
use crate::zoom::{self, ZOOM};
use sw_capture::eventfull_store::StoreError;
use sw_capture::{CaptureError, Captures, Tick, TickSpan, TrackId};
use ww_si::Micros;

/// How long scene 1, bits, shows: the word records for 6.1 s, then the whole word holds.
const BITS: Micros<u32> = Micros::new(9_000_000);

/// How long before scene 1 ends the view marks the column scene 2 dives into.
const MARK: Micros<u32> = Micros::new(1_500_000);

/// When scene 2's first dive arrives, into scene 2: the mark has grown to fill the view and goes.
const MARK_END: Micros<u32> = Micros::new(2_400_000);

/// How long the scenes show, before the rest.
const SCENES: Micros<u32> = Micros::new(BITS.get() + ZOOM.get());

/// How long the plain start page shows before the loop starts again.
const REST: Micros<u32> = Micros::new(3_000_000);

/// How long the loop lasts, every scene and the rest.
pub const LOOP: Micros<u32> = Micros::new(20_000_000);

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
}

impl core::fmt::Display for DemoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Capture(_) => f.write_str("the demo's capture failed"),
            Self::Store(_) => f.write_str("the demo's store refused its samples"),
        }
    }
}

impl core::error::Error for DemoError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Capture(e) => Some(e),
            Self::Store(e) => Some(e),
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
    /// Scenes begun since the director was made: one more is another store.
    begun: u64,
}

impl Director {
    /// A director at the loop's start, before its first step.
    pub fn new() -> Self {
        Self::default()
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
        if self.at >= SCENES {
            self.scene = None;
            return Ok(());
        }
        if self.scene.is_none() {
            self.scene = Some(Scene::bits()?);
            self.begun += 1;
        }
        match &mut self.scene {
            Some(scene) => Ok(scene.record(self.at)?),
            None => Ok(()),
        }
    }

    /// The store of the scene shown; none at rest, when the start page shows plain.
    pub fn captures(&self) -> Option<&Captures> {
        Some(&self.scene.as_ref()?.captures)
    }

    /// The track of the scene shown, whose lane the view shows; none at rest.
    pub fn track(&self) -> Option<TrackId> {
        Some(self.scene.as_ref()?.track)
    }

    /// Scenes begun so far: a reader of [Self::captures] reads it again when this moves.
    pub fn begun(&self) -> u64 {
        self.begun
    }

    /// Time into the loop.
    pub fn at(&self) -> Micros<u32> {
        self.at
    }

    /// The scene's time now, on its store's clock, one tick a nanosecond.
    pub fn now(&self) -> Tick {
        Tick(i64::from(self.at.get()) * 1_000)
    }

    /// How the view shows the scene now: following while the word records, then fitting it whole, then diving into
    /// it in scene 2.
    pub fn camera(&self) -> Camera {
        match &self.scene {
            Some(_) if self.at >= BITS => Camera::Show(zoom::span_at(Micros::new(self.at.get() - BITS.get()))),
            Some(scene) if scene.written.get() == WORD_SAMPLES.get() => Camera::Fit(zoom::word_span()),
            _ => Camera::Follow,
        }
    }

    /// The span the view marks now: the column scene 2 dives into, from shortly before scene 1 ends until the first
    /// dive arrives.
    pub fn mark(&self) -> Option<TickSpan> {
        let marked = self.at.get() + MARK.get() >= BITS.get() && self.at.get() < BITS.get() + MARK_END.get();
        (self.scene.is_some() && marked).then(zoom::target_span)
    }
}
