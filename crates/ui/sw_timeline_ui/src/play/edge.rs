//! The end of the lanes that play together as their player is told it: a take that still records moves it on (TL-376).
//!
//! Play that reaches the newest sample waits until the take is [CUSHION] further, then goes on that far behind it.
//! Followed sample by sample it would run dry at every callback of the device, a stutter in place of one short rest.

use eventfull_player::{Extent, ExtentSource};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api_types::ww_si::Millis;
use sw_capture::{Tick, Ticks};
use sw_session_host::lock::locked;
use sw_sound::{Reach, Reached};

/// How much further than where play waits the take is before play goes on, at normal speed.
const CUSHION: Millis<u64> = Millis::new(400);
/// How close to the end play counts as there: a few frames of a window, so the end is held before the sound runs dry.
const NEAR: Millis<u64> = Millis::new(60);

/// Where a play stands and how it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Course {
    /// The playhead.
    pub at: Tick,
    /// How many times real time it goes forward.
    pub times: u8,
    /// How long the device takes to play what it was given.
    pub latency: Duration,
}

/// The end of the lanes, for the player and for the timeline that drives it.
pub(super) struct Edge {
    reach: Reach,
    end: End,
    /// What the player reads, on its own threads too.
    told: Arc<Mutex<Extent>>,
}

/// The end last told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct End {
    at: Tick,
    /// A take still records: the end moves on.
    grows: bool,
    /// Play stands at it and it is held there.
    waits: bool,
}

impl Edge {
    pub(super) fn new(reach: Reach) -> Self {
        let now = reach.now();
        let end = End { at: now.span.end(), grows: now.grows, waits: false };
        let told = Arc::new(Mutex::new(Extent { span: now.span, live: now.grows }));
        Self { reach, end, told }
    }

    /// The extent last told, for a player to ask.
    pub(super) fn told(&self) -> Arc<dyn ExtentSource> {
        let told = Arc::clone(&self.told);
        Arc::new(move || *locked(&told))
    }

    /// The extent last told.
    pub(super) fn extent(&self) -> Extent {
        *locked(&self.told)
    }

    /// Takes `reach` in place of the one before, as lanes joined or left. A play that goes on behind a take, or waits at
    /// its end, does so still; the lanes start where they did.
    pub(super) fn renew(&mut self, reach: Reach) {
        let reached = reach.now();
        self.reach = reach;
        self.end = self.end.renewed(reached);
        if let Some(span) = eventfull_time::TickSpan::new(reached.span.start(), self.end.at) {
            *locked(&self.told) = Extent { span, live: self.end.grows };
        }
    }

    /// Looks how far the lanes reach now, for a play on `course`; none while it rests or plays backward.
    pub(super) fn look(&mut self, course: Option<Course>) {
        // the end of lanes without a take that records never moves
        if !self.end.grows {
            return;
        }
        let reached = self.reach.now();
        self.end = self.end.next(reached, course);
        if let Some(span) = eventfull_time::TickSpan::new(reached.span.start(), self.end.at) {
            *locked(&self.told) = Extent { span, live: self.end.grows };
        }
    }
}

impl End {
    /// The end to go on with once other lanes reach as far as `reached`: the one before where that lies behind a take
    /// that records, so play keeps its distance to it.
    fn renewed(self, reached: Reached) -> Self {
        let there = reached.span.end();
        if self.grows && reached.grows && self.at <= there {
            return self;
        }
        Self { at: there, grows: reached.grows, waits: false }
    }

    /// The end to tell once the lane reaches as far as `reached`.
    fn next(self, reached: Reached, course: Option<Course>) -> Self {
        let there = reached.span.end();
        let Some(course) = course.filter(|_| reached.grows) else {
            return Self { at: there, grows: reached.grows, waits: false };
        };
        let times = i64::from(course.times);
        // what the device still holds is played, but not heard yet
        let ahead = in_ticks(course.latency).0.saturating_mul(times);
        let near = ahead.saturating_add(in_ticks(NEAR.into()).0.saturating_mul(times));
        let is_there = course.at.0.saturating_add(near) >= self.at.0;
        let cushion = ahead.saturating_add(in_ticks(CUSHION.into()).0.saturating_mul(times));
        let is_far = there.0.saturating_sub(self.at.0) >= cushion;
        if is_there && !is_far {
            return Self { waits: true, ..self };
        }
        Self { at: there, grows: true, waits: false }
    }
}

/// `time` in the clock's ticks, a nanosecond each.
fn in_ticks(time: Duration) -> Ticks {
    Ticks(i64::try_from(time.as_nanos()).unwrap_or(i64::MAX))
}

/// How far before the playhead a take that records may end for a play to begin there: its newest sample is never quite
/// at the session's time.
pub(super) const AT_NEWEST: Ticks = Ticks(1_000_000_000);

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_time::TickSpan;

    const MS: i64 = 1_000_000;

    fn reached(end_ms: i64, grows: bool) -> Reached {
        Reached {
            span: TickSpan::new(Tick(0), Tick(end_ms * MS)).expect("ordered"),
            grows,
        }
    }

    fn at(ms: i64) -> Option<Course> {
        Some(Course { at: Tick(ms * MS), times: 1, latency: Duration::from_millis(20) })
    }

    fn end(at_ms: i64) -> End {
        End { at: Tick(at_ms * MS), grows: true, waits: false }
    }

    #[test]
    fn the_end_moves_with_the_take_while_play_is_far_behind_it() {
        assert_eq!(end(5_000).next(reached(5_010, true), at(3_000)), end(5_010));
    }

    #[test]
    fn play_at_the_end_waits_for_a_cushion_and_goes_on_behind_it() {
        let held = end(5_000).next(reached(5_010, true), at(4_950));
        assert_eq!(held, End { waits: true, ..end(5_000) }, "the end is held");
        assert_eq!(held.next(reached(5_400, true), at(4_999)), held, "until the take is far enough");
        let gone_on = held.next(reached(5_420, true), at(4_999));
        assert_eq!(gone_on, end(5_420), "then play goes on");
        assert_eq!(gone_on.next(reached(5_430, true), at(5_009)), end(5_430), "and does not wait again");
    }

    #[test]
    fn lanes_that_join_keep_a_wait_and_move_an_end_that_stood() {
        let held = End { waits: true, ..end(5_000) };
        assert_eq!(held.renewed(reached(5_100, true)), held, "play waits on for its cushion");
        let closed = End { grows: false, ..end(5_000) };
        assert_eq!(closed.renewed(reached(7_000, true)), end(7_000), "a take began past the file's end");
        assert_eq!(end(5_000).renewed(reached(4_000, true)), end(4_000), "a take that holds less");
        let ended = End { at: Tick(8_000 * MS), grows: false, waits: false };
        assert_eq!(end(5_000).renewed(reached(8_000, false)), ended, "no take is left");
    }

    #[test]
    fn a_wait_ends_as_the_take_ends_or_play_is_put_back() {
        let held = End { waits: true, ..end(5_000) };
        let ended = End { at: Tick(5_050 * MS), grows: false, waits: false };
        assert_eq!(held.next(reached(5_050, false), at(4_999)), ended, "the rest of a take that ended plays");
        assert_eq!(held.next(reached(5_050, true), at(1_000)), end(5_050), "put back");
        assert_eq!(held.next(reached(5_050, true), None), end(5_050), "paused");
    }
}
