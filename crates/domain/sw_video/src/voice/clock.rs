//! The clock of a sound card against the PC's: a line fitted to when each block was heard.

use eventfull_audio_in::ClockFit;
use std::time::Duration;
use ww_si::units::Frame;
use ww_si::{Index, Nanos};

/// How far off a fitted rate may be to be used, in parts per million; before that the card counts at its nominal rate.
const FIT_ERROR_MAX: f64 = 100.0;
/// How far the mean of the blocks' lateness reaches back, while the rate is not known.
const MEAN: Duration = Duration::from_secs(5);
/// How far a block may lie beside the line; past it the card counts anew.
const STRAY_MAX: Duration = Duration::from_millis(250);

/// Seconds from the host time `from` to `to`, below 0 for one before it.
// spirit-level: allow(exact-units-quantity) the line is fitted in f64 seconds, as `ClockFit` counts them
pub(super) fn seconds(from: Nanos<u64>, to: Nanos<u64>) -> f64 {
    (i128::from(to.get()) - i128::from(from.get())) as f64 / 1e9
}

/// Where the card's frames lie on the PC's clock.
pub(super) struct Clock {
    /// Frames a second, as the card says.
    pub(super) rate: f64,
    fit: ClockFit,
    /// The position and the host time the line counts from.
    first: Option<(Index<Frame, u64>, Nanos<u64>)>,
    /// Seconds the blocks came after their time at the nominal rate, a mean over the last [MEAN].
    late: f64,
    /// Seconds of sound in that mean.
    meant: f64,
    /// Whether a block with a time of the device came: one without it then tells nothing.
    is_stamped: bool,
    /// What is added to the card's positions, which may start again.
    shift: i64,
    /// The frame after the last one the card gave.
    pub(super) end: Index<Frame, u64>,
}

/// A line from the PC's clock to the card's frames.
pub(super) struct Line {
    /// The frame and the host time it counts from.
    pub(super) first: (Index<Frame, u64>, Nanos<u64>),
    /// Frames a second of the card's own clock.
    pub(super) rate: f64,
    /// Seconds after the first host time at which that frame was heard.
    late: f64,
    /// Seconds of the PC a second of the card.
    pub(super) host_per_card: f64,
}

impl Line {
    /// The card's frame heard `seconds` after the first host time.
    // spirit-level: allow(exact-units-quantity) the line is fitted in f64 seconds, as `ClockFit` counts them
    pub(super) fn frame(&self, seconds: f64) -> f64 {
        self.first.0.get() as f64 + (seconds - self.late) / self.host_per_card * self.rate
    }
}

impl Clock {
    pub(super) fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            fit: ClockFit::new(rate),
            first: None,
            late: 0.0,
            meant: 0.0,
            is_stamped: false,
            shift: 0,
            end: Index::new(0),
        }
    }

    /// The line so far: at the nominal rate until the fit knows better.
    pub(super) fn line(&self) -> Option<Line> {
        let first = self.first?;
        let is_known = self.fit.estimate().is_some_and(|clock| clock.ppm_error <= FIT_ERROR_MAX);
        let fitted = self.fit.line().filter(|_| is_known);
        let (late, host_per_card) = fitted.map_or((self.late, 1.0), |line| (line.seconds_at(0.0), line.host_per_device()));
        Some(Line { first, rate: self.rate, late, host_per_card })
    }

    /// Fits the block of `length` that the card gave at `position` and `host`, `Err` with a time that is not the
    /// device's; where it lies among the frames so far. A card that counts anew goes on where the PC's clock says.
    pub(super) fn place(
        &mut self,
        position: Index<Frame, u64>,
        host: Result<Nanos<u64>, Nanos<u64>>,
        length: Duration,
    ) -> Index<Frame, u64> {
        let (Ok(time) | Err(time)) = host;
        let mut at = position.get().saturating_add_signed(self.shift);
        let expected = self.line().map(|line| line.frame(seconds(line.first.1, time)));
        if let Some(expected) = expected.filter(|expected| (at as f64 - expected).abs() > STRAY_MAX.as_secs_f64() * self.rate) {
            at = (expected.max(0.0).round() as u64).max(self.end.get());
            let shift = i64::try_from(i128::from(at) - i128::from(position.get())).unwrap_or(0);
            *self = Self { shift, end: self.end, ..Self::new(self.rate as u32) };
        }
        if host.is_ok() || !self.is_stamped {
            self.is_stamped |= host.is_ok();
            self.fit(Index::new(at), time, length);
        }
        Index::new(at)
    }

    fn fit(&mut self, at: Index<Frame, u64>, host: Nanos<u64>, length: Duration) {
        let first = *self.first.get_or_insert((at, host));
        self.fit.add(at.get(), host.get());
        let late = seconds(first.1, host) - (at.get() as f64 - first.0.get() as f64) / self.rate;
        let length = length.as_secs_f64();
        self.meant = (self.meant + length).min(MEAN.as_secs_f64());
        self.late += (late - self.late) * (length / self.meant).min(1.0);
    }
}
