//! Scene 4's writer: two PWM lanes and their filtered outputs recorded live, the outputs drawing the word in XY.

use super::{NONCE, RECORD, Writer};
use crate::DemoError;
use crate::pwm::{BIT_RATE, BITS, OUT_RATE, PERIOD, Pwm as Signals};
use crate::zoom::{between, smoothstep};
use core::num::NonZeroU16;
use sw_capture::eventfull_store::{SeriesWriter, StoreError};
use sw_capture::{Capture, CaptureError, Captures, RunId, SeriesTrack, SessionClock, Tick, TickSpan, TrackHints, TrackId};
use ww_si::units::Sample;
use ww_si::{Count, Magnitude, Micros};
use ww_tape::Element;

/// The labels of scene 4's lanes, top to bottom: each PWM, its filtered output under it.
pub const PWM_LABELS: [&str; 4] = ["PWM X", "X out", "PWM Y", "Y out"];

/// How long the PWM records: the pen's whole path, 8 s.
pub(crate) const RECORDING: Micros<u32> = Micros::new((BITS.get() * 1_000_000 / BIT_RATE.get() as u64) as u32);

/// How long the view takes to zoom into the PWM once it is recorded.
const ZOOM_IN: Micros<u32> = Micros::new(2_000_000);

/// When the few carrier periods the zoom ends on start, into the recording.
const ZOOM_AT: Micros<u32> = Micros::new(4_000_000);

/// Carrier periods the zoom ends on: the pulses wide enough to tell their widths apart.
const ZOOM_PERIODS: u64 = 8;

/// Filtered samples written between two seals of every track: about 100 ms, so the XY view, which reads sealed
/// samples, and the lanes grow as the pen draws.
const SEAL_EVERY: Count<Sample, u64> = Count::new(OUT_RATE.get() as u64 / 10);

/// The shape of a PWM lane's track: one bool at the bit clock.
const fn pwm(label: &'static str) -> SeriesTrack<'static> {
    SeriesTrack {
        label,
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::Bool,
        rate: BIT_RATE,
        scale: Magnitude::ONE,
    }
}

/// The shape of a filtered output's track: its level, 0 to 1 of the supply, at the output's rate.
const fn filtered(label: &'static str) -> SeriesTrack<'static> {
    SeriesTrack {
        label,
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::F32,
        rate: OUT_RATE,
        scale: Magnitude::ONE,
    }
}

/// The tracks, in the order of [PWM_LABELS].
const TRACKS: [SeriesTrack<'static>; 4] = [
    pwm(PWM_LABELS[0]),
    filtered(PWM_LABELS[1]),
    pwm(PWM_LABELS[2]),
    filtered(PWM_LABELS[3]),
];

/// Scene 4 in a store of its own: the run and its four tracks.
pub(crate) struct Pwm {
    /// The run and its tracks' writer; dropped before the store.
    writing: (Capture, Outputs),
    pub(crate) captures: Captures,
    /// The scene's run.
    pub(crate) run: RunId,
    /// The tracks, in the order of [PWM_LABELS].
    pub(crate) tracks: [TrackId; 4],
}

impl Pwm {
    /// Scene 4 in a store of its own, its tracks added, nothing written yet.
    pub(crate) fn begin() -> Result<Self, DemoError> {
        let captures = Captures::in_memory(SessionClock::new(RECORD, Tick(0)))?;
        let mut capture = captures.begin(NONCE)?;
        let (tracks, outputs) = Outputs::add(&mut capture)?;
        Ok(Self { run: capture.id(), captures, writing: (capture, outputs), tracks })
    }

    /// Writes the samples up to `into` the scene, the pen's whole path at most; seals every track each
    /// [SEAL_EVERY] and at the end.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), StoreError> {
        self.writing.1.record(into)
    }

    /// Whether the pen still draws.
    pub(crate) fn recording(&self) -> bool {
        self.writing.1.recording()
    }

    /// The span the view shows `into` the scene: none while the PWM records and the view follows it; then a zoom from
    /// the whole recording into a few carrier periods, which holds.
    pub(crate) fn span_at(into: Micros<u32>) -> Option<TickSpan> {
        let after = into.get().checked_sub(RECORDING.get())?;
        let whole = (0.0, f64::from(RECORDING.get()) * 1_000.0);
        // A period of 20 samples at 200 kHz: 100 µs, 100 000 ticks.
        #[expect(clippy::cast_precision_loss, reason = "a few periods' ticks, below 2^53")]
        let periods = (ZOOM_PERIODS * PERIOD.get() * (1_000_000_000 / u64::from(BIT_RATE.get()))) as f64;
        let target = (f64::from(ZOOM_AT.get()) * 1_000.0, periods);
        let part = (f64::from(after) / f64::from(ZOOM_IN.get())).min(1.0);
        let (start, length) = between(whole, target, smoothstep(part));
        // Ticks of the 8 s recording, far inside an i64 and exact in an f64.
        #[expect(clippy::cast_possible_truncation, reason = "a tick of the recording, rounded")]
        let (from, to) = (start.round() as i64, (start + length).round() as i64);
        TickSpan::new(Tick(from), Tick(to.max(from + 1)))
    }
}

/// The four tracks of the PWM outputs being written, from their tick 0.
pub(crate) struct Outputs {
    /// The tracks' writers, in the order of [PWM_LABELS].
    writers: [SeriesWriter; 4],
    signals: Signals,
    /// Filtered samples of each output written when the last seal came.
    sealed: Count<Sample, u64>,
    /// The samples of the next write, kept to spare an allocation each step: each PWM's, then each output's.
    parts: ([Vec<bool>; 2], [Vec<f32>; 2]),
}

impl Writer for Outputs {
    /// The tracks, in the order of [PWM_LABELS].
    type Tracks = [TrackId; 4];

    fn add(capture: &mut Capture) -> Result<([TrackId; 4], Self), CaptureError> {
        let [pwm_x, out_x, pwm_y, out_y] = &TRACKS;
        let mut add = |shape| capture.add_series(shape, Tick(0), TrackHints::default());
        let [(t0, w0), (t1, w1), (t2, w2), (t3, w3)] = [add(pwm_x)?, add(out_x)?, add(pwm_y)?, add(out_y)?];
        let outputs = Self {
            writers: [w0, w1, w2, w3],
            signals: Signals::new(),
            sealed: Count::new(0),
            parts: Default::default(),
        };
        Ok(([t0, t1, t2, t3], outputs))
    }

    fn whole(mut self) -> Result<(), StoreError> {
        self.record(RECORDING)
    }
}

impl Outputs {
    /// Writes the samples up to `into` the scene, the pen's whole path at most; seals every track each
    /// [SEAL_EVERY] and at the end.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), StoreError> {
        let due = Count::new(u64::from(into.get()) * u64::from(BIT_RATE.get()) / 1_000_000);
        let (bits, out) = &mut self.parts;
        bits.iter_mut().for_each(Vec::clear);
        out.iter_mut().for_each(Vec::clear);
        self.signals.make(due, bits, out);
        if bits[0].is_empty() {
            return Ok(());
        }
        let [pwm_x, out_x, pwm_y, out_y] = &mut self.writers;
        pwm_x.push_samples(&bits[0])?;
        out_x.push_samples(&out[0])?;
        pwm_y.push_samples(&bits[1])?;
        out_y.push_samples(&out[1])?;
        let written = self.signals.made().get() / (BIT_RATE.get() / OUT_RATE.get()) as u64;
        if written >= self.sealed.get() + SEAL_EVERY.get() || self.signals.made() == BITS {
            for writer in &mut self.writers {
                writer.seal()?;
            }
            self.sealed = Count::new(written);
        }
        Ok(())
    }

    /// Whether the pen still draws.
    pub(crate) fn recording(&self) -> bool {
        self.signals.made() != BITS
    }
}
