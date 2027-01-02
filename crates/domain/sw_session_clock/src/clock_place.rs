//! Where a clock sits on the session's: the one way from its ticks to session times and back.

use core::fmt;
use eventfull_time::{ClockKey, ClockMap, MapSegment, Ratio64, Rounding, Tick, TickSpan};

/// A clock whose ticks are longer or shorter than a nanosecond by one in this many, or less, counts nanoseconds and drifts.
const DRIFT: u128 = 1_000;

/// Where a clock of a run sits on the session's clock.
///
/// It is opaque on purpose: a tick of the run is not always a nanosecond, so no number added to one gives its time in
/// the session. A session time is a [Tick] of the session's clock here, which counts nanoseconds.
///
/// An `i64` of short ticks reaches less far than one of nanoseconds. A session time outside what the run counts has no
/// tick there: [Self::tick_floor], [Self::tick_ceil] and [Self::ticks] say `None`, which means "nothing there" and is no
/// error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockPlace(Line);

/// The line from the ticks of a clock to session times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// A tick is a nanosecond: the session time of tick 0.
    Offset(Tick),
    /// A tick is `slope` nanoseconds, and tick `run` is at `session`.
    Sloped { run: Tick, session: Tick, slope: Ratio64 },
}

impl ClockPlace {
    /// The session's own clock: each tick is where it counts.
    pub const SESSION: Self = Self::starting_at(Tick(0));

    /// A clock of nanoseconds whose tick 0 is at `zero` of the session.
    pub const fn starting_at(zero: Tick) -> Self {
        Self(Line::Offset(zero))
    }

    /// A clock that the line of `segment` maps onto the session's, also past the ends of the segment; `None` where its
    /// tick 0 is at no session time.
    ///
    /// A clock that drifts against the session's by a thousandth or less counts nanoseconds: it is placed by its tick 0.
    pub fn of_segment(segment: &MapSegment) -> Option<Self> {
        let (length, unit) = segment.slope().parts();
        if u128::from(length.abs_diff(unit)) * DRIFT <= u128::from(unit) {
            return segment.map_line(Tick(0), Rounding::NearestEven).map(Self::starting_at);
        }
        let zero = segment.map_line(Tick(0), Rounding::Floor)?;
        let is_whole = segment.map_line(Tick(0), Rounding::Ceil) == Some(zero);
        let (run, session) = if is_whole { (Tick(0), zero) } else { (segment.a0(), segment.b0()) };
        Some(Self(Line::Sloped { run, session, slope: segment.slope() }))
    }

    /// The place on the session's clock of a clock that is here on a third one, where the session's clock is at `session`.
    #[must_use]
    pub(crate) fn seen_from(self, session: Tick) -> Self {
        let on_session = |at: Tick| Tick(at.0.saturating_sub(session.0));
        Self(match self.0 {
            Line::Offset(zero) => Line::Offset(on_session(zero)),
            Line::Sloped { run, session, slope } => Line::Sloped { run, session: on_session(session), slope },
        })
    }

    /// The session time of the clock's tick 0.
    pub fn zero(self) -> Tick {
        self.to_session(Tick(0))
    }

    /// This place where a tick is a nanosecond, for `what`, which takes no other.
    ///
    /// # Errors
    ///
    /// [OtherSteps] for a clock that counts in other steps, with a reason that names `what`.
    pub fn of_nanoseconds(self, what: &'static str) -> Result<Self, OtherSteps> {
        match self.0 {
            Line::Offset(_) => Ok(self),
            Line::Sloped { .. } => Err(OtherSteps { what }),
        }
    }

    /// When `tick` is in the session, rounded down to a nanosecond; the last or first session time for one past it.
    pub fn to_session(self, tick: Tick) -> Tick {
        self.forth(tick, Rounding::Floor).unwrap_or_else(|end| end)
    }

    /// [Self::to_session], or `None` for a tick past the last or first session time.
    pub fn checked_to_session(self, tick: Tick) -> Option<Tick> {
        self.forth(tick, Rounding::Floor).ok()
    }

    /// The session times `span` of the clock's ticks touches, rounded outward. An instant stays one.
    pub fn span_to_session(self, span: TickSpan) -> TickSpan {
        let start = self.to_session(span.start());
        if span.is_instant() {
            return TickSpan::instant(start);
        }
        let end = self.forth(span.end(), Rounding::Ceil).unwrap_or_else(|end| end);
        ordered(start, end)
    }

    /// The last tick at or before `at` of the session; `None` outside what the clock counts.
    pub fn tick_floor(self, at: Tick) -> Option<Tick> {
        self.back(at, Rounding::Floor).ok()
    }

    /// The first tick at or after `at` of the session; `None` outside what the clock counts.
    pub fn tick_ceil(self, at: Tick) -> Option<Tick> {
        self.back(at, Rounding::Ceil).ok()
    }

    /// [Self::tick_floor] to search by among what the run holds: for a time outside what the clock counts, the end of its
    /// count on that side. Never a time of an item.
    pub fn search_floor(self, at: Tick) -> Tick {
        self.back(at, Rounding::Floor).unwrap_or_else(|end| end)
    }

    /// [Self::tick_ceil] to search by, as [Self::search_floor] is. What starts before it starts before `at`.
    pub fn search_ceil(self, at: Tick) -> Tick {
        self.back(at, Rounding::Ceil).unwrap_or_else(|end| end)
    }

    /// The ticks that `span` of the session touches, rounded outward, as far as the clock counts; `None` where it counts
    /// none of them.
    pub fn ticks(self, span: TickSpan) -> Option<TickSpan> {
        let is_after = self.back(span.start(), Rounding::Floor) == Err(end_toward(false));
        let is_before = self.back(span.end(), Rounding::Ceil) == Err(end_toward(true));
        (!is_after && !is_before).then(|| self.search_ticks(span))
    }

    /// [Self::ticks] to search by, as [Self::search_floor] is: an instant at an end of the count where it counts none of
    /// them.
    pub fn search_ticks(self, span: TickSpan) -> TickSpan {
        ordered(self.search_floor(span.start()), self.search_ceil(span.end()))
    }

    /// The session time of what was at `at` of the session, once its clock moved from here to `now`.
    pub fn carry(self, at: Tick, now: Self) -> Tick {
        let by = i128::from(now.zero().0) - i128::from(self.zero().0);
        let at = i128::from(at.0) + by;
        Tick(i64::try_from(at).unwrap_or(if at < 0 { i64::MIN } else { i64::MAX }))
    }

    /// The map of `clock`, which sits here, onto `session`, the session's own.
    pub fn map(self, clock: ClockKey, session: ClockKey) -> ClockMap {
        match self.0 {
            Line::Offset(zero) => ClockMap::offset(clock, session, Tick(0), zero),
            Line::Sloped { run, session: at, slope } => {
                ClockMap::new(clock, session, vec![line(run, at, slope)]).expect("one segment is in order")
            }
        }
    }

    /// The session time of `tick`; the end of the count it is past as the error.
    fn forth(self, tick: Tick, rounding: Rounding) -> Result<Tick, Tick> {
        match self.0 {
            Line::Offset(zero) => tick.0.checked_add(zero.0).map(Tick).ok_or(end_toward(zero.0 < 0)),
            Line::Sloped { run, session, slope } => line(run, session, slope).map_line(tick, rounding).ok_or(end_toward(tick < run)),
        }
    }

    /// The tick at session time `at`; the end of the count it is past as the error.
    fn back(self, at: Tick, rounding: Rounding) -> Result<Tick, Tick> {
        match self.0 {
            Line::Offset(zero) => at.0.checked_sub(zero.0).map(Tick).ok_or(end_toward(zero.0 > 0)),
            Line::Sloped { run, session, slope } => {
                line(session, run, slope.recip()).map_line(at, rounding).ok_or(end_toward(at < session))
            }
        }
    }
}

/// The line through `from` and `to` with `slope`.
fn line(from: Tick, to: Tick, slope: Ratio64) -> MapSegment {
    MapSegment::new(from, None, to, slope, 0).expect("a segment without an end is not empty")
}

/// The first tick there is, or the last.
const fn end_toward(is_first: bool) -> Tick {
    Tick(if is_first { i64::MIN } else { i64::MAX })
}

/// The span from `start` to `end`, which is never before it.
fn ordered(start: Tick, end: Tick) -> TickSpan {
    TickSpan::new(start, end).expect("a place keeps the order of times")
}

/// A recording counts in other steps than nanoseconds, where only nanoseconds are taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherSteps {
    what: &'static str,
}

impl fmt::Display for OtherSteps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the recording counts time in steps other than a nanosecond, and {} cannot take that yet",
            self.what
        )
    }
}

impl core::error::Error for OtherSteps {}

#[cfg(test)]
mod tests {
    use super::*;

    const PICO: u64 = 1_000;
    const FEMTO: u64 = 1_000_000;
    const FIRST: Tick = Tick(i64::MIN);
    const LAST: Tick = Tick(i64::MAX);

    /// A clock whose tick is a nanosecond divided by `parts`, its tick 0 at `zero`.
    fn fine(parts: u64, zero: i64) -> ClockPlace {
        let slope = Ratio64::new(1, parts).expect("not zero");
        ClockPlace::of_segment(&line(Tick(0), Tick(zero), slope)).expect("its tick 0 is in the session")
    }

    fn span(start: i64, end: i64) -> TickSpan {
        TickSpan::new(Tick(start), Tick(end)).expect("in order")
    }

    #[test]
    fn a_clock_of_nanoseconds_is_moved_by_one_addition() {
        let place = ClockPlace::starting_at(Tick(-100));
        assert_eq!(place.to_session(Tick(40)), Tick(-60));
        assert_eq!((place.tick_floor(Tick(-60)), place.tick_ceil(Tick(-60))), (Some(Tick(40)), Some(Tick(40))));
        assert_eq!(place.ticks(span(-60, 0)), Some(span(40, 100)));
        assert_eq!(place.span_to_session(span(40, 100)), span(-60, 0));
        assert_eq!(place.zero(), Tick(-100));
        assert_eq!(ClockPlace::SESSION.to_session(Tick(7)), Tick(7));
    }

    #[test]
    fn fine_ticks_round_down_and_up() {
        for (parts, one) in [(PICO, 1_000), (FEMTO, 1_000_000)] {
            let place = fine(parts, 50);
            assert_eq!(place.to_session(Tick(one)), Tick(51), "a whole nanosecond is exact");
            assert_eq!(place.to_session(Tick(one - 1)), Tick(50), "within one, down");
            assert_eq!((place.tick_floor(Tick(52)), place.tick_ceil(Tick(52))), (Some(Tick(2 * one)), Some(Tick(2 * one))));
            assert_eq!(place.ticks(span(50, 52)), Some(span(0, 2 * one)));
            assert_eq!(place.span_to_session(span(1, one + 1)), span(50, 52), "outward at both ends");
            assert_eq!(place.span_to_session(span(1, 1)), span(50, 50), "an instant stays one");
        }
    }

    #[test]
    fn ticks_longer_than_a_nanosecond_round_both_ways() {
        let thousand = Ratio64::new(1_000, 1).expect("not zero");
        let place = ClockPlace::of_segment(&line(Tick(0), Tick(50), thousand)).expect("placed");
        assert_eq!((place.tick_floor(Tick(51)), place.tick_ceil(Tick(51))), (Some(Tick(0)), Some(Tick(1))));
        assert_eq!((place.tick_floor(Tick(49)), place.tick_ceil(Tick(49))), (Some(Tick(-1)), Some(Tick(0))));
        assert_eq!(place.ticks(span(51, 1_049)), Some(span(0, 1)), "outward");
    }

    #[test]
    fn negative_times_round_down_too() {
        for (parts, one) in [(PICO, 1_000), (FEMTO, 1_000_000)] {
            let place = fine(parts, 0);
            assert_eq!(place.to_session(Tick(-1)), Tick(-1), "down, not toward zero");
            assert_eq!(place.to_session(Tick(-one)), Tick(-1));
            assert_eq!(place.to_session(Tick(-one - 1)), Tick(-2));
            assert_eq!(place.span_to_session(span(-one - 1, -1)), span(-2, 0));
            assert_eq!(place.tick_floor(Tick(-3)), Some(Tick(-3 * one)));
        }
    }

    #[test]
    fn nothing_is_outside_what_a_fine_clock_counts() {
        for (parts, one) in [(PICO, 1_000), (FEMTO, 1_000_000)] {
            let place = fine(parts, 0);
            let last = i64::MAX / one;
            assert_eq!(place.tick_floor(Tick(last)), Some(Tick(last * one)), "the last nanosecond it counts");
            for at in [last + 1, i64::MAX] {
                assert_eq!((place.tick_floor(Tick(at)), place.tick_ceil(Tick(at))), (None, None));
                assert_eq!((place.search_floor(Tick(at)), place.search_ceil(Tick(at))), (LAST, LAST));
            }
            for at in [-last - 1, i64::MIN] {
                assert_eq!((place.tick_floor(Tick(at)), place.tick_ceil(Tick(at))), (None, None));
                assert_eq!((place.search_floor(Tick(at)), place.search_ceil(Tick(at))), (FIRST, FIRST));
            }
            assert_eq!(place.ticks(span(last + 1, i64::MAX)), None, "after all of it");
            assert_eq!(place.ticks(span(i64::MIN, -last - 1)), None, "before all of it");
            assert_eq!(place.search_ticks(span(last + 1, i64::MAX)), TickSpan::instant(LAST), "nothing to find there");
            let all = TickSpan::new(FIRST, LAST).expect("in order");
            assert_eq!(place.ticks(all), Some(all), "a window wider than the run has all of it");
            assert_eq!(place.ticks(span(0, i64::MAX)), TickSpan::new(Tick(0), LAST));
        }
    }

    #[test]
    fn both_ends_of_the_count_are_placed() {
        for (parts, one) in [(PICO, 1_000), (FEMTO, 1_000_000)] {
            let place = fine(parts, 0);
            assert_eq!(place.to_session(LAST), Tick(i64::MAX / one));
            assert_eq!(place.to_session(FIRST), Tick(i64::MIN / one - 1), "down");
            let late = fine(parts, i64::MAX);
            assert_eq!(late.to_session(Tick(one)), LAST, "past the session's last time");
            assert_eq!(late.checked_to_session(Tick(one)), None);
            assert_eq!(late.tick_floor(LAST), Some(Tick(0)));
        }
        let (after, before) = (ClockPlace::starting_at(Tick(10)), ClockPlace::starting_at(Tick(-10)));
        assert_eq!((after.to_session(LAST), after.checked_to_session(LAST)), (LAST, None));
        assert_eq!((before.to_session(FIRST), before.checked_to_session(FIRST)), (FIRST, None));
        assert_eq!((after.tick_floor(FIRST), after.search_floor(FIRST)), (None, FIRST));
        assert_eq!((before.tick_ceil(LAST), before.search_ceil(LAST)), (None, LAST));
        assert_eq!(before.ticks(span(i64::MAX - 5, i64::MAX)), None);
    }

    #[test]
    fn a_line_without_a_whole_zero_keeps_its_own_point() {
        let slope = Ratio64::new(1, PICO).expect("not zero");
        let place = ClockPlace::of_segment(&line(Tick(500), Tick(7), slope)).expect("placed");
        assert_eq!(place.to_session(Tick(500)), Tick(7));
        assert_eq!(place.tick_floor(Tick(7)), Some(Tick(500)));
        assert_eq!(place.zero(), Tick(6));
    }

    #[test]
    fn a_clock_that_drifts_counts_nanoseconds() {
        let drifts = Ratio64::new(1_000_050, 1_000_000).expect("not zero");
        let place = ClockPlace::of_segment(&line(Tick(0), Tick(9), drifts)).expect("placed");
        assert_eq!(place, ClockPlace::starting_at(Tick(9)));
        assert_eq!(place.of_nanoseconds("an export"), Ok(place));
    }

    #[test]
    fn a_fine_clock_is_refused_with_the_reason() {
        let refused = fine(PICO, 0).of_nanoseconds("a decoder").expect_err("finer than a nanosecond");
        let says = "the recording counts time in steps other than a nanosecond, and a decoder cannot take that yet";
        assert_eq!(refused.to_string(), says);
    }

    #[test]
    fn the_map_and_a_move_agree_with_the_place() {
        for place in [ClockPlace::starting_at(Tick(30)), fine(PICO, 30), fine(FEMTO, 30)] {
            let map = place.map(ClockKey(1), ClockKey(2));
            assert_eq!(map.segments().first().and_then(ClockPlace::of_segment), Some(place));
        }
        let (before, now) = (fine(PICO, 30), fine(PICO, -12));
        assert_eq!(before.carry(Tick(31), now), now.to_session(Tick(1_000)));
        assert_eq!(ClockPlace::SESSION.carry(LAST, ClockPlace::starting_at(Tick(5))), LAST);
    }
}
