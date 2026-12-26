//! The session's time axis.

use ww_api::prelude::*;
use ww_si::origins::UnixEpoch;
use ww_si::units::Second;
use ww_si::{MarkerId, Nanos, Offset, Point, Reference, ReferenceHow};

/// The session's timeline, whose zero is known only at run time.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SessionClock;

impl Reference for SessionClock {
    const ID: MarkerId<'static> = MarkerId { crate_name: "sw_api_types", name: "SessionClock" };
    const NAME: &'static str = "the start of the session's first tape";
    const HOW: ReferenceHow = ReferenceHow::RunTime;
}

ww_si::origin! {
    /// The zero of a session's timeline: the start of its first tape, saved in the project.
    pub struct SessionZero { unit: Second, symbol: "s", offset: Offset::ZERO, reference: SessionClock }
}

/// A point on the session's timeline.
pub type SessionTime = Point<SessionZero, Nanos<i64>>;

/// A length of time on the session's timeline.
pub type SessionSpan = Nanos<i64>;

/// A moment of the calendar in UTC, as the clock of the PC that wrote it had it.
pub type WallTime = Point<UnixEpoch, Nanos<i64>>;

/// A half-open span of session time, from `start` up to `end`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TimeRange {
    /// The first instant in the range.
    pub start: SessionTime,
    /// The first instant after the range, never before `start`.
    pub end: SessionTime,
}

impl TimeRange {
    /// The range from `start` up to `end`.
    ///
    /// # Errors
    ///
    /// [EndBeforeStart] when `end` is before `start`.
    pub fn new(start: SessionTime, end: SessionTime) -> Result<Self, EndBeforeStart> {
        if end < start {
            return Err(EndBeforeStart);
        }
        Ok(Self { start, end })
    }

    /// Whether `at` lies in the range.
    #[must_use]
    pub fn contains(&self, at: SessionTime) -> bool {
        self.start <= at && at < self.end
    }
}

/// A time range whose end lies before its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndBeforeStart;

impl core::fmt::Display for EndBeforeStart {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the end of the range lies before its start")
    }
}

impl core::error::Error for EndBeforeStart {}

#[cfg(test)]
mod tests {
    use super::{EndBeforeStart, SessionTime, TimeRange};
    use ww_si::Nanos;

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    #[test]
    fn a_range_holds_its_start_and_not_its_end() {
        let range = TimeRange::new(at(-5), at(10)).expect("the end follows the start");
        assert!(range.contains(at(-5)));
        assert!(range.contains(at(9)));
        assert!(!range.contains(at(10)));
        assert!(!range.contains(at(-6)));
    }

    #[test]
    fn an_empty_range_is_allowed_and_holds_nothing() {
        let range = TimeRange::new(at(3), at(3)).expect("an empty range is a range");
        assert!(!range.contains(at(3)));
    }

    #[test]
    fn an_end_before_the_start_is_refused() {
        assert_eq!(TimeRange::new(at(10), at(9)), Err(EndBeforeStart));
    }
}
