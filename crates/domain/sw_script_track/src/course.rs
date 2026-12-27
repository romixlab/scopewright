//! Where the playhead is, from what the timeline told once (SCR-13): the engine and the timeline reckon with the same.

use core::ops::Range;
use sw_api_types::{SessionTime, TimeRange};
use sw_view_api::PlayCourse;
use ww_si::Nanos;

/// How far the playhead may be off its course before the timeline tells a new one: a sound player leads the time, and its
/// clock is not the session's.
pub const OFF_COURSE_MAX: Nanos<i64> = Nanos::new(20_000_000);

/// How far play went on the timeline since its course was told, in nanoseconds of the timeline: at 4x four a nanosecond.
/// Negative for what lay behind it then.
pub(crate) type Way = i64;

/// Where a stretch lies on the way of a course. Places are counted from where the course began, the way it plays: one ahead
/// of it is positive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reach {
    /// The first place in the stretch, and the first past it.
    span: Range<Way>,
    /// The loop play goes around in, in the same places.
    looped: Option<Range<Way>>,
}

/// A [PlayCourse] that goes somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Course {
    told: PlayCourse,
}

impl Course {
    /// The course `told`; `None` when its speed is 0.
    pub fn new(told: PlayCourse) -> Option<Self> {
        (told.speed != 0).then_some(Self { told })
    }

    /// What was told.
    pub const fn told(&self) -> &PlayCourse {
        &self.told
    }

    /// Whether it plays backwards.
    pub const fn is_backwards(&self) -> bool {
        self.told.speed < 0
    }

    /// Where the playhead is at `now`.
    pub fn at(&self, now: SessionTime) -> SessionTime {
        let way = self.way(now);
        let straight = self.told.at.raw().saturating_add(if self.is_backwards() { -way } else { way });
        let at = match self.loops_from(self.told.at.raw()) {
            Some(looped) if self.is_past(straight, &looped) => around(straight, &looped),
            _ => straight,
        };
        SessionTime::new(Nanos::new(at))
    }

    /// How far the playhead `at` a place at `now` is ahead of this course, the way it plays; negative behind it. In a loop
    /// the shorter way counts.
    pub fn ahead(&self, at: SessionTime, now: SessionTime) -> Nanos<i64> {
        let mut off = at.raw().saturating_sub(self.at(now).raw());
        if self.is_backwards() {
            off = -off;
        }
        if let Some(looped) = self.loops_from(self.told.at.raw()).filter(|looped| looped.contains(&at.raw())) {
            let len = looped.end - looped.start;
            off = (off + len / 2).rem_euclid(len) - len / 2;
        }
        Nanos::new(off)
    }

    /// How far play went by `now`, its end counted.
    pub(crate) fn way(&self, now: SessionTime) -> Way {
        let times = i64::from(self.told.speed.unsigned_abs());
        let way = now.raw().saturating_sub(self.told.when.raw()).max(0).saturating_mul(times);
        self.end().map_or(way, |end| way.min(end))
    }

    /// When play has gone `way`.
    pub(crate) fn when(&self, way: Way) -> SessionTime {
        let times = i64::from(self.told.speed.unsigned_abs());
        let after = way.div_euclid(times) + i64::from(way.rem_euclid(times) != 0);
        SessionTime::new(Nanos::new(self.told.when.raw().saturating_add(after)))
    }

    /// The first way after `done` at which play meets the place `at`; `None` when it meets it no more.
    pub(crate) fn meets(&self, at: SessionTime, done: Way) -> Option<Way> {
        let (from, at) = (self.told.at.raw(), at.raw());
        let first = if self.is_backwards() {
            from.checked_sub(at)?
        } else {
            at.checked_sub(from)?
        };
        let way = match self.loops_from(from) {
            Some(looped) if looped.contains(&at) => {
                let len = looped.end - looped.start;
                // before the loop is entered nothing in it lies behind
                let is_inside = looped.contains(&from);
                let least = if is_inside { first.rem_euclid(len) } else { first };
                let after = done.saturating_add(1);
                let after = if is_inside { after } else { after.max(least) };
                least + passes(after - least, len) * len
            }
            // past the loop play never comes
            Some(looped) if self.is_past(at, &looped) => return None,
            _ => first,
        };
        (way > done && self.is_gone(way)).then_some(way)
    }

    /// Where the stretch from `start` to `end` lies on the way. Its end is outside; backwards play comes in at the end, and its
    /// start is outside.
    pub(crate) fn reach(&self, TimeRange { start, end }: TimeRange) -> Reach {
        let from = self.told.at.raw();
        let looped = self.loops_from(from);
        if self.is_backwards() {
            // a loop holds its start and not its end, also backwards
            let place = |at: i64| from.saturating_sub(at).saturating_add(1);
            Reach {
                span: from.saturating_sub(end.raw())..from.saturating_sub(start.raw()),
                looped: looped.map(|looped| place(looped.end)..place(looped.start)),
            }
        } else {
            let place = |at: i64| at.saturating_sub(from);
            Reach {
                span: place(start.raw())..place(end.raw()),
                looped: looped.map(|looped| place(looped.start)..place(looped.end)),
            }
        }
    }

    /// The first way after `done` at which play comes into `reach` anew; `None` when it comes no more.
    pub(crate) fn comes_into(&self, reach: &Reach, done: Way) -> Option<Way> {
        reach.next_start(done).filter(|way| self.is_gone(*way))
    }

    /// The first way after `done` at which play is out of `reach`; `None` when it never is. Play that begins right at the end is
    /// out of it at 0: it may have jumped there from inside.
    pub(crate) fn goes_out_of(&self, reach: &Reach, done: Way) -> Option<Way> {
        reach.next_end(done).filter(|way| self.is_gone(*way))
    }

    /// Whether play goes as far as `way` before it pauses.
    fn is_gone(&self, way: Way) -> bool {
        self.end().is_none_or(|end| way <= end)
    }

    /// The loop play goes around in from the place `from` on: none for one that lies behind it.
    fn loops_from(&self, from: i64) -> Option<Range<i64>> {
        let TimeRange { start, end } = self.told.looped?;
        let looped = start.raw()..end.raw();
        let is_ahead = if self.is_backwards() {
            from >= looped.start
        } else {
            from < looped.end
        };
        (is_ahead && !looped.is_empty()).then_some(looped)
    }

    /// Whether the place `at` lies past the loop, the way it plays.
    fn is_past(&self, at: i64, looped: &Range<i64>) -> bool {
        if self.is_backwards() { at < looped.start } else { at >= looped.end }
    }

    /// The way to where play pauses.
    fn end(&self) -> Option<Way> {
        let way = self.told.until?.raw().saturating_sub(self.told.at.raw());
        Some(if self.is_backwards() { -way } else { way }.max(0))
    }
}

impl Reach {
    /// Since which way play has been in the stretch without a break, where it is in it at `way`. [Way::MIN] for a loop that lies
    /// in the stretch as a whole and that play was in from the start.
    pub(crate) fn held_since(&self, way: Way) -> Option<Way> {
        let looped = self.looped.as_ref().filter(|looped| looped.start <= 0 || way >= looped.start);
        let Some(looped) = looped else {
            return self.span.contains(&way).then_some(self.span.start);
        };
        let place = around(way, looped);
        if !self.span.contains(&place) {
            return None;
        }
        let is_first = looped.start > 0 && way < looped.end;
        let from_start = self.span.start <= looped.start;
        Some(match (from_start, self.holds(looped)) {
            (true, true) if looped.start <= 0 => Way::MIN,
            (true, true) => self.span.start,
            // it came in before the loop began
            (true, false) if is_first => self.span.start,
            (true, false) => way - (place - looped.start),
            (false, _) => way - (place - self.span.start),
        })
    }

    /// Whether the whole of `looped` lies in the stretch: no pass goes out of it.
    fn holds(&self, looped: &Range<Way>) -> bool {
        self.span.start <= looped.start && self.span.end >= looped.end
    }

    /// The first and the last place of the stretch in `looped`, the last outside; `None` where a pass meets neither edge.
    fn part(&self, looped: &Range<Way>) -> Option<Range<Way>> {
        let part = self.span.start.max(looped.start)..self.span.end.min(looped.end);
        (!part.is_empty() && !self.holds(looped)).then_some(part)
    }

    fn next_start(&self, done: Way) -> Option<Way> {
        let is_straight = |looped: &Range<Way>| looped.start > 0 && self.span.start <= looped.start;
        let straight = self.looped.as_ref().is_none_or(is_straight) && !self.span.is_empty();
        let straight = (straight && self.span.start > done).then_some(self.span.start);
        let around = self.looped.as_ref().and_then(|looped| {
            let part = self.part(looped)?;
            let len = looped.end - looped.start;
            // the first pass goes on with what began before the loop
            let first = if self.span.start <= looped.start {
                part.start + len
            } else {
                part.start
            };
            Some(pass_after(done, (first, len), looped.start > 0))
        });
        straight.into_iter().chain(around).min()
    }

    fn next_end(&self, done: Way) -> Option<Way> {
        let is_straight = |looped: &Range<Way>| looped.start > 0 && self.span.end <= looped.start;
        let straight = self.looped.as_ref().is_none_or(is_straight) && !self.span.is_empty();
        let straight = (straight && self.span.end > done).then_some(self.span.end);
        let around = self.looped.as_ref().and_then(|looped| {
            let part = self.part(looped)?;
            Some(pass_after(done, (part.end, looped.end - looped.start), looped.start > 0))
        });
        straight.into_iter().chain(around).min()
    }
}

/// The first way after `done` that is `first` or whole passes of `len` from it; none before `first` where `is_first` says that
/// the loop begins there.
const fn pass_after(done: Way, (first, len): (Way, i64), is_first: bool) -> Way {
    let after = done.saturating_add(1);
    if is_first && after <= first {
        return first;
    }
    first + passes(after - first, len) * len
}

/// How many whole passes of `len` it takes to go `far` or further.
const fn passes(far: Way, len: i64) -> i64 {
    far.div_euclid(len) + (far.rem_euclid(len) != 0) as i64
}

fn around(at: i64, looped: &Range<i64>) -> i64 {
    looped.start + (at - looped.start).rem_euclid(looped.end - looped.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(at: i64) -> SessionTime {
        SessionTime::new(Nanos::new(at))
    }

    fn course(at: i64, speed: i8, looped: Option<(i64, i64)>, until: Option<i64>) -> Course {
        let looped = looped.map(|(start, end)| TimeRange { start: time(start), end: time(end) });
        let told = PlayCourse {
            at: time(at),
            when: time(1000),
            speed,
            looped,
            until: until.map(time),
            asked_by: None,
        };
        Course::new(told).expect("it goes")
    }

    /// Every way up to `last` at which `course` meets `at`.
    fn met(course: &Course, at: i64, last: Way) -> Vec<Way> {
        let mut done = -1;
        let next = || {
            done = course.meets(time(at), done).filter(|way| *way <= last)?;
            Some(done)
        };
        core::iter::from_fn(next).collect()
    }

    #[test]
    fn a_straight_course_meets_a_place_once() {
        let forward = course(100, 1, None, None);
        assert_eq!(
            [met(&forward, 150, 1000), met(&forward, 100, 1000), met(&forward, 99, 1000)],
            [vec![50], vec![0], vec![]]
        );
        let back = course(100, -2, None, None);
        assert_eq!([met(&back, 50, 1000), met(&back, 101, 1000)], [vec![50], vec![]]);
        assert_eq!(back.when(50), time(1025), "twice as fast");
        assert_eq!(back.when(51), time(1026), "never before it is there");
        assert_eq!(back.at(time(1025)), time(50));
    }

    #[test]
    fn a_loop_meets_a_place_at_each_pass() {
        let inside = course(120, 1, Some((100, 200)), None);
        assert_eq!(met(&inside, 150, 250), [30, 130, 230]);
        assert_eq!(met(&inside, 110, 250), [90, 190], "behind it first");
        assert_eq!(met(&inside, 200, 1000), Vec::<Way>::new(), "the end of the loop is its start");
        assert_eq!(inside.at(time(1090)), time(110));
        let before = course(50, 1, Some((100, 200)), None);
        assert_eq!(met(&before, 60, 1000), [10], "not in the loop");
        assert_eq!(met(&before, 110, 200), [60, 160]);
        let back = course(120, -1, Some((100, 200)), None);
        assert_eq!(met(&back, 110, 250), [10, 110, 210]);
        assert_eq!(met(&back, 150, 250), [70, 170]);
        let past = course(300, 1, Some((100, 200)), None);
        assert_eq!(met(&past, 150, 1000), Vec::<Way>::new(), "a loop behind is not entered");
        assert_eq!(past.at(time(1100)), time(400));
    }

    #[test]
    fn a_play_to_a_place_meets_nothing_past_it() {
        let to = course(100, 1, None, Some(150));
        assert_eq!([met(&to, 150, 1000), met(&to, 151, 1000)], [vec![50], vec![]]);
        assert_eq!(to.at(time(9000)), time(150));
    }

    #[test]
    fn how_far_it_is_off_goes_around_a_loop() {
        let looped = course(190, 1, Some((100, 200)), None);
        assert_eq!(looped.ahead(time(105), time(1010)), Nanos::new(5), "the course says 100");
        assert_eq!(looped.ahead(time(195), time(1010)), Nanos::new(-5));
        assert_eq!(course(100, -1, None, None).ahead(time(80), time(1010)), Nanos::new(10), "further on, backwards");
    }

    /// Where `course` comes into the stretch from `start` to `end` and is out of it again, up to the way `last`.
    fn turns(course: &Course, (start, end): (i64, i64), last: Way) -> (Vec<Way>, Vec<Way>) {
        let reach = course.reach(TimeRange { start: time(start), end: time(end) });
        let all = |next: &dyn Fn(Way) -> Option<Way>| -> Vec<Way> {
            let mut done = -1;
            core::iter::from_fn(|| {
                done = next(done).filter(|way| *way <= last)?;
                Some(done)
            })
            .collect()
        };
        let found = (all(&|done| course.comes_into(&reach, done)), all(&|done| course.goes_out_of(&reach, done)));
        // the place at each way says the same
        for way in 0..=last {
            let is_in = reach.held_since(way);
            let came = found.0.iter().rev().find(|came| **came <= way);
            let gone = found.1.iter().rev().find(|gone| **gone <= way);
            if let Some(came) = came.filter(|came| gone.is_none_or(|gone| gone <= *came)) {
                assert_eq!(is_in, Some(*came), "at the way {way}");
            } else if gone.is_some() {
                assert_eq!(is_in, None, "at the way {way}");
            }
        }
        found
    }

    #[test]
    fn a_straight_course_goes_through_a_stretch_once() {
        let forward = course(100, 1, None, None);
        assert_eq!(turns(&forward, (120, 150), 100), (vec![20], vec![50]));
        assert_eq!(turns(&forward, (80, 150), 100), (vec![], vec![50]), "it began inside");
        assert_eq!(turns(&forward, (80, 100), 100), (vec![], vec![0]), "the end is outside: it is out at once");
        let back = course(100, -1, None, None);
        assert_eq!(turns(&back, (50, 80), 100), (vec![20], vec![50]));
        assert_eq!(turns(&back, (50, 100), 100), (vec![0], vec![50]), "backwards its end is where it comes in");
        assert_eq!(turns(&back, (100, 120), 100), (vec![], vec![0]), "and its start is outside");
        let to = course(100, 1, None, Some(150));
        assert_eq!(turns(&to, (120, 160), 50), (vec![20], vec![]), "it pauses inside");
    }

    #[test]
    fn a_loop_goes_through_a_stretch_at_each_pass() {
        let inside = course(120, 1, Some((100, 200)), None);
        assert_eq!(turns(&inside, (130, 150), 250), (vec![10, 110, 210], vec![30, 130, 230]));
        assert_eq!(turns(&inside, (150, 250), 250), (vec![30, 130, 230], vec![80, 180]), "out where the loop turns");
        assert_eq!(turns(&inside, (50, 110), 250), (vec![80, 180], vec![90, 190]), "in where it turns");
        assert_eq!(turns(&inside, (100, 200), 1_000), (vec![], vec![]), "the whole loop lies in it");
        let before = course(50, 1, Some((100, 200)), None);
        assert_eq!(turns(&before, (60, 90), 300), (vec![10], vec![40]), "before the loop");
        assert_eq!(turns(&before, (60, 150), 300), (vec![10, 150, 250], vec![100, 200, 300]));
        assert_eq!(turns(&before, (60, 300), 300), (vec![10], vec![]), "from before it on");
        let back = course(120, -1, Some((100, 200)), None);
        assert_eq!(turns(&back, (150, 180), 250), (vec![40, 140, 240], vec![70, 170]));
    }
}
