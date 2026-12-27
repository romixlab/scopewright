//! Which entries play meets, and when (SCR-13). It knows neither a clock nor a script: it is told how the timeline plays
//! and what time it is.

use crate::course::{Course, Way};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use sw_api_types::{EntryRef, SessionTime, TimeRange};
use sw_script_api::{EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, ScriptId};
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
    /// Nothing holds it any more: the entries were stopped or switched off, it was taken away, or its script did not start.
    Over,
}

/// What became due.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Due {
    /// The stretches play left, before what starts.
    pub left: Vec<Left>,
    /// To start, in their order.
    pub starts: Vec<Met>,
    /// The entry whose start was one too many within a second.
    pub circling: Option<EntryRef>,
}

/// Follows play over the entries.
#[derive(Debug, Default)]
pub struct Engine {
    course: Option<Course>,
    /// The way up to which every entry was met.
    done: Way,
    /// Play began, or began elsewhere, and nothing was taken since.
    is_fresh: bool,
    /// The stretches play is in. A pause leaves none.
    inside: BTreeSet<EntryRef>,
    /// Those left by something else than play, until they are taken.
    over: Vec<EntryRef>,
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
                (self.course, self.done, self.is_fresh) = (Course::new(course), -1, true);
                self.once.clear();
            }
            PlayTold::Corrected(told) if self.is_news(told.when) => {
                let Some(course) = Course::new(told) else {
                    self.course = None;
                    return;
                };
                self.is_fresh |= self.course.is_none();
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

    /// How it plays; `None` at rest.
    pub const fn course(&self) -> Option<&Course> {
        self.course.as_ref()
    }

    /// Whether the timeline plays.
    pub const fn plays(&self) -> bool {
        self.course().is_some()
    }

    /// Forgets how often entries started lately: the person switched them on again.
    pub fn start_over(&mut self) {
        self.starts.clear();
    }

    /// Whether play is in the stretch `entry`.
    pub fn is_in(&self, entry: EntryRef) -> bool {
        self.inside.contains(&entry)
    }

    /// Whether play is in no stretch, and none waits to be told as left.
    pub fn is_out(&self) -> bool {
        self.inside.is_empty() && self.over.is_empty()
    }

    /// Leaves the stretch `entry`, if play is in it: play comes into it again at its edge, or when it begins inside.
    pub fn leave(&mut self, entry: EntryRef) {
        if self.inside.remove(&entry) {
            self.over.push(entry);
        }
    }

    /// Leaves every stretch, as [Self::leave] does one.
    pub fn leave_all(&mut self) {
        self.over.extend(std::mem::take(&mut self.inside));
    }

    /// Forgets the stretches play was in, without telling them as left: nobody is there to end their runs.
    pub fn forget(&mut self) {
        self.inside.clear();
        self.over.clear();
    }

    /// When the next of `entries` starts or is left; `None` when none is, or the timeline does not play.
    pub fn next_due(&self, entries: &[Entry]) -> Option<SessionTime> {
        let course = self.course.as_ref()?;
        let next = |entry: &Entry| {
            let start = self.next_start(course, entry, self.done);
            let end = span_of(entry).filter(|_| self.is_in(entry.entry));
            let end = end.and_then(|span| course.goes_out_of(&course.reach(span), self.done));
            start.into_iter().chain(end).min()
        };
        entries.iter().filter_map(next).min().map(|way| course.when(way))
    }

    /// The entries due after `now` and within `ahead` of it, the next first, each once.
    pub fn coming(&self, entries: &[Entry], now: SessionTime, ahead: Nanos<i64>) -> Vec<Met> {
        let Some(course) = self.course else { return Vec::new() };
        let last = SessionTime::new(Nanos::new(now.raw().saturating_add(ahead.get())));
        let done = self.done.max(course.way(now));
        let mut coming: Vec<(Way, Entry)> = entries
            .iter()
            .filter_map(|entry| Some((self.next_start(&course, entry, done)?, *entry)))
            .filter(|(way, _)| course.when(*way) <= last)
            .collect();
        coming.sort_by_key(|(way, entry)| (*way, entry.entry));
        coming.into_iter().map(|(way, entry)| met(&course, (way, entry))).collect()
    }

    /// What of `entries` became due up to `now`, each once: of passes of a loop that went by meanwhile the last counts. A
    /// stretch play came into and left meanwhile starts nothing. One that is no more among `entries` is left.
    pub fn take_due(&mut self, entries: &[Entry], now: SessionTime) -> Due {
        let mut due = Due { left: self.take_over(entries), ..Due::default() };
        let Some(course) = self.course else { return due };
        let to = course.way(now).max(self.done);
        let mut starts: BTreeMap<(Way, EntryRef), Entry> = BTreeMap::new();
        for entry in entries {
            let start = match span_of(entry) {
                Some(span) => {
                    let (left, start) = self.turn(&course, (entry, span), to);
                    if let Some(why) = left {
                        self.inside.remove(&entry.entry);
                        due.left.push(Left { entry: entry.entry, why });
                    }
                    start
                }
                None => last_met(&course, entry, (self.done, to)),
            };
            if let Some(at) = start.filter(|_| self.may_start(&course, entry)) {
                starts.insert((at, entry.entry), *entry);
            }
        }
        if self.is_fresh {
            // the stretches play goes on in are those of this play
            let goes_on = |entry: &&Entry| entry.when.passes == EntryPasses::Once && self.inside.contains(&entry.entry);
            self.once.extend(entries.iter().filter(goes_on).map(|entry| entry.entry));
        }
        (self.done, self.is_fresh) = (to, false);
        for ((at, id), entry) in starts {
            if self.is_circle(now) {
                due.circling = Some(id);
                break;
            }
            self.note_start(&entry);
            due.starts.push(met(&course, (at, entry)));
        }
        due
    }

    /// The stretches that something else than play left, with those that are not among `entries` any more.
    fn take_over(&mut self, entries: &[Entry]) -> Vec<Left> {
        let mut over = std::mem::take(&mut self.over);
        if !self.inside.is_empty() {
            let is_there = |entry: &&Entry| entry.when.runs == EntryRuns::InPlay && span_of(entry).is_some();
            let there: BTreeSet<EntryRef> = entries.iter().filter(is_there).map(|entry| entry.entry).collect();
            over.extend(self.inside.extract_if(.., |entry| !there.contains(entry)));
        }
        over.into_iter().map(|entry| Left { entry, why: LeftWhy::Over }).collect()
    }

    /// Whether play left the stretch `entry` over `span` since the last look and why, and the way at which it came in
    /// after that; play has gone the way `to`.
    fn turn(&self, course: &Course, (entry, span): (&Entry, TimeRange), to: Way) -> (Option<LeftWhy>, Option<Way>) {
        let began = self.done.saturating_add(1);
        let reach = course.reach(span);
        // a stretch for the one way is no place for play the other way
        let held = |way| reach.held_since(way).filter(|_| goes(course, entry));
        let since = held(to);
        let came = since.filter(|since| *since > self.done);
        if !self.is_in(entry.entry) {
            // play that begins inside comes in there
            return (None, came.or_else(|| since.filter(|_| self.is_fresh).map(|_| began)));
        }
        if self.is_fresh && held(began).is_none() {
            return (Some(LeftWhy::Jumped), came);
        }
        // it was in it already where play went on
        let last = if self.is_fresh { began } else { self.done };
        if since.is_some_and(|since| since <= last) {
            return (None, None);
        }
        (Some(LeftWhy::Passed), came)
    }

    /// Notes that `entry` starts.
    fn note_start(&mut self, entry: &Entry) {
        if entry.when.passes == EntryPasses::Once {
            self.once.insert(entry.entry);
        }
        if span_of(entry).is_some() {
            self.inside.insert(entry.entry);
        }
    }

    /// The first way after `done` at which `entry` starts.
    fn next_start(&self, course: &Course, entry: &Entry, done: Way) -> Option<Way> {
        if !self.may_start(course, entry) {
            return None;
        }
        match span_of(entry) {
            Some(span) => course.comes_into(&course.reach(span), done),
            None => meets(course, entry, done),
        }
    }

    fn is_news(&self, when: SessionTime) -> bool {
        self.course.is_none_or(|course| course.told().when <= when)
    }

    /// Whether this play may start `entry` at all.
    fn may_start(&self, course: &Course, entry: &Entry) -> bool {
        entry.when.runs == EntryRuns::InPlay && goes(course, entry) && !self.once.contains(&entry.entry)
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

/// Whether `entry` runs the way `course` plays.
fn goes(course: &Course, entry: &Entry) -> bool {
    !course.is_backwards() || entry.when.ways == EntryWays::Both
}

/// The start of an entry at a way of `course`.
fn met(course: &Course, (way, entry): (Way, Entry)) -> Met {
    Met { entry, planned: course.when(way), speed: course.told().speed }
}

/// The span of an entry that play goes through; `None` for one at a time.
const fn span_of(entry: &Entry) -> Option<TimeRange> {
    match entry.place {
        EntryPlace::Stretch(span) => Some(span),
        _ => None,
    }
}

/// The first way after `done` at which play meets `entry` at its time. A check is not played.
fn meets(course: &Course, entry: &Entry, done: Way) -> Option<Way> {
    match entry.place {
        EntryPlace::Moment(at) => course.meets(at, done),
        _ => None,
    }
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
mod tests;
