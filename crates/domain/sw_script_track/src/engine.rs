//! Which entries play meets, and when (SCR-13). It knows neither a clock nor a script: it is told how the timeline plays
//! and what time it is.

use crate::course::{Course, Way};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use sw_api_types::{EntryRef, SessionTime};
use sw_script_api::{EntryPasses, EntryPlace, EntryRuns, EntrySkipped, EntryWays, EntryWhen, ScriptId};
use sw_view_api::PlayTold;
use ww_si::Nanos;

/// Most starts within [CIRCLE]; one more switches the entries off.
const STARTS_MAX: usize = 8;
/// The time [STARTS_MAX] counts in.
const CIRCLE: Nanos<i64> = Nanos::new(1_000_000_000);

/// An entry as play meets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its id.
    pub entry: EntryRef,
    /// The script it starts.
    pub script: ScriptId,
    /// Where it is.
    pub place: EntryPlace,
    /// When it runs.
    pub when: EntryWhen,
}

/// An entry play met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Met {
    /// The entry.
    pub entry: Entry,
    /// When it was to start.
    pub planned: SessionTime,
    /// How fast play went, in times real time; negative backwards.
    pub speed: i8,
}

/// A stretch play left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    /// Its entry.
    pub entry: EntryRef,
    /// Why.
    pub why: LeftWhy,
}

/// Why play is out of a stretch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftWhy {
    /// Play passed its end.
    Passed,
    /// Play went on elsewhere.
    Jumped,
    /// Nothing plays it any more: the project closed, or the entries were switched off.
    Over,
}

/// What became due.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Due {
    /// The stretches play left, before what starts.
    pub left: Vec<Left>,
    /// To start, in their order.
    pub starts: Vec<Met>,
    /// Met and not started.
    pub skipped: Vec<(EntryRef, EntrySkipped)>,
    /// The entry whose start was one too many within a second.
    pub circling: Option<EntryRef>,
}

/// Follows play over the entries.
#[derive(Debug, Default)]
pub struct Engine {
    course: Option<Course>,
    /// The way up to which every entry was met.
    done: Way,
    /// The entries this play started that run once per play.
    once: BTreeSet<EntryRef>,
    /// When the last starts were, oldest first.
    starts: VecDeque<SessionTime>,
}

impl Engine {
    /// Takes how the timeline plays. What it says of a time before the last is passed over: calls may overtake each other.
    pub fn told(&mut self, told: PlayTold) {
        match told {
            PlayTold::Playing(course) if self.is_news(course.when) => {
                (self.course, self.done) = (Course::new(course), -1);
                self.once.clear();
            }
            PlayTold::Corrected(told) if self.is_news(told.when) => {
                let Some(course) = Course::new(told) else {
                    self.course = None;
                    return;
                };
                self.done = self.course.map_or(-1, |was| {
                    // what was due and not taken yet stays due; what the new course has passed already is due now
                    let lag = self.done.saturating_sub(was.way(told.when));
                    lag.saturating_sub(was.ahead(told.at, told.when).get())
                });
                self.course = Some(course);
            }
            PlayTold::Playing(_) | PlayTold::Corrected(_) => {}
            PlayTold::Paused | PlayTold::Unknown(_) => self.course = None,
        }
    }

    /// Whether the timeline plays.
    pub const fn plays(&self) -> bool {
        self.course.is_some()
    }

    /// Forgets how often entries started lately: the person switched them on again.
    pub fn start_over(&mut self) {
        self.starts.clear();
    }

    /// When the next of `entries` is due; `None` when none is, or the timeline does not play.
    pub fn next_due(&self, entries: &[Entry]) -> Option<SessionTime> {
        let course = self.course.as_ref()?;
        let ways = entries
            .iter()
            .filter(|entry| self.may_meet(course, entry))
            .filter_map(|entry| meets(course, entry, self.done));
        ways.min().map(|way| course.when(way))
    }

    /// The entries due after `now` and within `ahead` of it, the next first, each once.
    pub fn coming(&self, entries: &[Entry], now: SessionTime, ahead: Nanos<i64>) -> Vec<Met> {
        let Some(course) = self.course else { return Vec::new() };
        let last = SessionTime::new(Nanos::new(now.raw().saturating_add(ahead.get())));
        let done = self.done.max(course.way(now));
        let mut coming: Vec<(Way, Entry)> = entries
            .iter()
            .filter(|entry| matches!(entry.place, EntryPlace::Moment(_)) && self.may_meet(&course, entry))
            .filter_map(|entry| Some((meets(&course, entry, done)?, *entry)))
            .filter(|(way, _)| course.when(*way) <= last)
            .collect();
        coming.sort_by_key(|(way, entry)| (*way, entry.entry));
        let met = |(way, entry)| Met { entry, planned: course.when(way), speed: course.told().speed };
        coming.into_iter().map(met).collect()
    }

    /// What of `entries` became due up to `now`, each once: of passes of a loop that went by meanwhile the last counts.
    pub fn take_due(&mut self, entries: &[Entry], now: SessionTime) -> Due {
        let Some(course) = self.course else { return Due::default() };
        let way = course.way(now);
        let mut met: BTreeMap<(Way, EntryRef), Entry> = BTreeMap::new();
        for entry in entries.iter().filter(|entry| self.may_meet(&course, entry)) {
            if let Some(at) = last_met(&course, entry, (self.done, way)) {
                met.insert((at, entry.entry), *entry);
            }
        }
        self.done = self.done.max(way);
        let mut due = Due::default();
        for ((at, id), entry) in met {
            if matches!(entry.place, EntryPlace::Stretch(_) | EntryPlace::OnTrack { .. } | EntryPlace::Unknown(_)) {
                due.skipped.push((id, EntrySkipped::Stretch));
                continue;
            }
            if self.is_circle(now) {
                due.circling = Some(id);
                break;
            }
            if entry.when.passes == EntryPasses::Once {
                self.once.insert(id);
            }
            due.starts.push(Met { entry, planned: course.when(at), speed: course.told().speed });
        }
        due
    }

    fn is_news(&self, when: SessionTime) -> bool {
        self.course.is_none_or(|course| course.told().when <= when)
    }

    /// Whether this play may meet `entry` at all.
    fn may_meet(&self, course: &Course, entry: &Entry) -> bool {
        entry.when.runs == EntryRuns::InPlay
            && (!course.is_backwards() || entry.when.ways == EntryWays::Both)
            && !self.once.contains(&entry.entry)
    }

    /// Notes a start at `now`; whether it is one too many.
    fn is_circle(&mut self, now: SessionTime) -> bool {
        while self.starts.front().is_some_and(|first| now.raw().saturating_sub(first.raw()) >= CIRCLE.get()) {
            self.starts.pop_front();
        }
        self.starts.push_back(now);
        self.starts.len() > STARTS_MAX
    }
}

/// The place where play meets `entry`: a stretch at the end it comes to first.
fn place(course: &Course, entry: &Entry) -> Option<SessionTime> {
    match entry.place {
        EntryPlace::Moment(at) => Some(at),
        EntryPlace::Stretch(span) if course.is_backwards() => Some(span.end),
        EntryPlace::Stretch(span) => Some(span.start),
        // a check is not played
        EntryPlace::OnTrack { .. } | EntryPlace::Unknown(_) => None,
    }
}

fn meets(course: &Course, entry: &Entry, done: Way) -> Option<Way> {
    course.meets(place(course, entry)?, done)
}

/// The last way after `done` and up to `way` at which play met `entry`.
fn last_met(course: &Course, entry: &Entry, (done, way): (Way, Way)) -> Option<Way> {
    let first = meets(course, entry, done).filter(|at| *at <= way)?;
    let Some(second) = meets(course, entry, first).filter(|at| *at <= way) else {
        return Some(first);
    };
    let pass = second - first;
    Some(first + (way - first) / pass * pass)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::TimeRange;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_view_api::PlayCourse;

    fn time(at: i64) -> SessionTime {
        SessionTime::new(Nanos::new(at))
    }

    fn id(ordinal: u64) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
    }

    fn moment(number: u64, at: i64) -> Entry {
        let when = EntryWhen {
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
        };
        Entry {
            entry: id(number),
            script: ScriptId(1),
            place: EntryPlace::Moment(time(at)),
            when,
        }
    }

    /// Play from `at`, told at the host time `when`.
    fn plays((at, when): (i64, i64), speed: i8) -> PlayCourse {
        PlayCourse {
            at: time(at),
            when: time(when),
            speed,
            looped: None,
            until: None,
            asked_by: None,
        }
    }

    fn started(due: &Due) -> Vec<(EntryRef, i64)> {
        due.starts.iter().map(|met| (met.entry.entry, met.planned.raw())).collect()
    }

    #[test]
    fn play_starts_each_moment_it_crosses() {
        let (mut engine, entries) = (Engine::default(), [moment(1, 100), moment(2, 150), moment(3, 50)]);
        assert_eq!(engine.next_due(&entries), None, "nothing plays");
        engine.told(PlayTold::Playing(plays((100, 1000), 1)));
        assert_eq!(engine.next_due(&entries), Some(time(1000)), "the one it starts on");
        assert_eq!(started(&engine.take_due(&entries, time(1000))), [(id(1), 1000)]);
        assert_eq!(engine.next_due(&entries), Some(time(1050)));
        assert_eq!(started(&engine.take_due(&entries, time(1049))), []);
        assert_eq!(started(&engine.take_due(&entries, time(1300))), [(id(2), 1050)], "late, and when it was to start");
        assert_eq!(engine.next_due(&entries), None);
    }

    #[test]
    fn a_jump_skips_what_lies_between() {
        let (mut engine, entries) = (Engine::default(), [moment(1, 50), moment(2, 150)]);
        engine.told(PlayTold::Playing(plays((0, 1000), 1)));
        engine.told(PlayTold::Playing(plays((100, 1010), 1)));
        assert_eq!(started(&engine.take_due(&entries, time(1100))), [(id(2), 1060)]);
    }

    #[test]
    fn a_correction_skips_nothing_and_starts_nothing_twice() {
        let (mut engine, entries) = (Engine::default(), [moment(1, 50), moment(2, 150)]);
        engine.told(PlayTold::Playing(plays((0, 1000), 1)));
        // the sound was 60 ahead of where the course said 10
        engine.told(PlayTold::Corrected(plays((70, 1010), 1)));
        assert_eq!(started(&engine.take_due(&entries, time(1010))), [(id(1), 990)], "passed on the way");
        // and now behind: it crosses 50 again
        engine.told(PlayTold::Corrected(plays((40, 1020), 1)));
        assert_eq!(started(&engine.take_due(&entries, time(1100))), []);
        assert_eq!(started(&engine.take_due(&entries, time(1130))), [(id(2), 1130)]);
    }

    #[test]
    fn a_pause_starts_nothing_and_old_news_counts_for_nothing() {
        let (mut engine, entries) = (Engine::default(), [moment(1, 50)]);
        engine.told(PlayTold::Playing(plays((0, 1000), 1)));
        engine.told(PlayTold::Playing(plays((49, 900), 1)));
        assert_eq!(engine.next_due(&entries), Some(time(1050)), "the later one was told first");
        engine.told(PlayTold::Paused);
        assert_eq!(engine.take_due(&entries, time(2000)), Due::default());
    }

    #[test]
    fn a_loop_starts_at_each_pass_and_once_per_play_only_once() {
        let mut once = moment(2, 130);
        once.when.passes = EntryPasses::Once;
        let (mut engine, entries) = (Engine::default(), [moment(1, 120), once]);
        let looped = Some(TimeRange { start: time(100), end: time(200) });
        engine.told(PlayTold::Playing(PlayCourse { looped, ..plays((100, 1000), 1) }));
        assert_eq!(started(&engine.take_due(&entries, time(1050))), [(id(1), 1020), (id(2), 1030)]);
        assert_eq!(started(&engine.take_due(&entries, time(1150))), [(id(1), 1120)]);
        assert_eq!(started(&engine.take_due(&entries, time(1450))), [(id(1), 1420)], "passes that went by count once");
        engine.told(PlayTold::Playing(PlayCourse { looped, ..plays((100, 1500), 1) }));
        assert_eq!(started(&engine.take_due(&entries, time(1550))), [(id(1), 1520), (id(2), 1530)], "a new play");
    }

    #[test]
    fn backwards_meets_only_what_runs_both_ways() {
        let mut both = moment(2, 40);
        both.when.ways = EntryWays::Both;
        let (mut engine, entries) = (Engine::default(), [moment(1, 50), both]);
        engine.told(PlayTold::Playing(plays((100, 1000), -2)));
        let due = engine.take_due(&entries, time(1100));
        assert_eq!(started(&due), [(id(2), 1030)]);
        assert_eq!(due.starts[0].speed, -2);
    }

    #[test]
    fn what_comes_within_a_time_is_known_ahead() {
        let (mut engine, entries) = (Engine::default(), [moment(1, 150), moment(2, 120), moment(3, 400), moment(4, 90)]);
        let coming = |engine: &Engine, now, ahead| -> Vec<_> {
            let met = engine.coming(&entries, time(now), Nanos::new(ahead)).into_iter();
            met.map(|met| (met.entry.entry, met.planned.raw())).collect()
        };
        assert_eq!(coming(&engine, 1000, 500), [], "nothing plays");
        engine.told(PlayTold::Playing(plays((100, 1000), 1)));
        assert_eq!(coming(&engine, 1000, 100), [(id(2), 1020), (id(1), 1050)], "the next first, none behind it");
        assert_eq!(coming(&engine, 1030, 270), [(id(1), 1050), (id(3), 1300)]);
        assert_eq!(coming(&engine, 1030, 269), [(id(1), 1050)]);
    }

    #[test]
    fn a_stretch_is_said_to_be_skipped() {
        let mut stretch = moment(1, 0);
        stretch.place = EntryPlace::Stretch(TimeRange { start: time(20), end: time(40) });
        let mut engine = Engine::default();
        engine.told(PlayTold::Playing(plays((0, 1000), 1)));
        assert_eq!(engine.take_due(&[stretch], time(1030)).skipped, [(id(1), EntrySkipped::Stretch)]);
    }

    #[test]
    fn an_entry_that_jumps_back_before_itself_is_a_circle() {
        let (mut engine, entries) = (Engine::default(), [moment(1, 10)]);
        for round in 0..8 {
            engine.told(PlayTold::Playing(plays((0, round * 100), 1)));
            let due = engine.take_due(&entries, time(round * 100 + 50));
            assert_eq!((due.starts.len(), due.circling), (1, None), "round {round}");
        }
        engine.told(PlayTold::Playing(plays((0, 800), 1)));
        let due = engine.take_due(&entries, time(850));
        assert_eq!((due.starts.len(), due.circling), (0, Some(id(1))));
        engine.start_over();
        engine.told(PlayTold::Playing(plays((0, 900), 1)));
        assert_eq!(engine.take_due(&entries, time(950)).starts.len(), 1);
    }
}
