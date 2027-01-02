//! A decoder as the tracks it reads know it: it names what to keep of them, then says how far it is.

use super::{Keeps, clip};
use eventfull_core::TrackId;
use eventfull_store::{Judge, StoreError};
use eventfull_time::{Tick, TickSpan};
use logweaver_marks::Text;
use sw_items::keep_rule::StoredKeepAroundOwned;
use sw_session_clock::ClockPlace;
use ww_si::Nanos;

/// The least a decoder is taken to be behind what it read: an item it makes may begin that much earlier.
const BEHIND_MIN: Nanos<i64> = Nanos::new(1_000_000_000);
/// The most it is taken to be behind, however long its items were. Data past it that an item still names is gone, which the rule's
/// state counts.
const BEHIND_MAX: Nanos<i64> = Nanos::new(10_000_000_000);
/// The longest stretch named at once: items close to each other are kept as one.
const STRETCH_MAX: Nanos<i64> = Nanos::new(1_000_000_000);
/// How far a decoder reads before it says so again.
const STEP: Nanos<i64> = Nanos::new(50_000_000);
/// Longest reason of a stretch, in bytes.
const WHY_MAX: usize = 256;

/// An item that a decoder made, in session time.
#[derive(Debug, Clone, Copy)]
pub struct Found<'a> {
    /// The track it is on.
    pub on: TrackId,
    /// Its start.
    pub start: Nanos<i64>,
    /// Its end; its start for an instant.
    pub end: Nanos<i64>,
    /// The item in one line: why the data around it is kept.
    pub line: &'a str,
}

/// A stretch to keep that the next item may still make longer.
#[derive(Debug)]
struct Stretch {
    from: i64,
    /// Past its last tick.
    to: i64,
    why: String,
}

/// One track a decoder reads.
#[derive(Debug)]
struct Kept {
    track: TrackId,
    judge: Judge,
    /// Named to the store once no item can make it longer: data waits for it as the mark stays before it.
    open: Option<Stretch>,
}

/// What a decoder tells the tracks it reads.
///
/// Dropped without [Self::finished] it counts as hung: what it did not read waits, up to what the rule allows, for a decoder of
/// its name that begins again.
#[derive(Debug)]
pub struct KeepReader {
    keeps: Keeps,
    tracks: Vec<Kept>,
    /// Where the clock of the tracks sits on the session's.
    place: ClockPlace,
    /// The longest item so far.
    longest: Nanos<i64>,
    /// How far it said it is.
    told: Option<i64>,
    /// A refusal is in the log.
    is_refused: bool,
}

impl KeepReader {
    /// The reader of the tracks that `judges` speak for, whose clock sits at `place` on the session's.
    pub fn new(keeps: Keeps, judges: Vec<(TrackId, Judge)>, place: ClockPlace) -> Self {
        Self {
            keeps,
            tracks: judges.into_iter().map(|(track, judge)| Kept { track, judge, open: None }).collect(),
            place,
            longest: Nanos::new(0),
            told: None,
            is_refused: false,
        }
    }

    /// Whether a rule of its tracks keeps data around items such as its own: whether [Self::found] has anything to ask.
    pub fn looks_for_items(&self) -> bool {
        let rules = self.tracks.iter().filter_map(|kept| self.keeps.rule(kept.track));
        rules.into_iter().any(|rule| !rule.around.is_empty())
    }

    /// Keeps the data around the item `found` on each track whose rule asks for it: `is_one` says whether the item is of those an
    /// entry of the rule names. Call it before [Self::read_to] passes the item.
    pub fn found(&mut self, found: Found<'_>, is_one: impl Fn(&StoredKeepAroundOwned) -> bool) {
        let length = found.end.get().saturating_sub(found.start.get());
        self.longest = self.longest.max(Nanos::new(length));
        for at in 0..self.tracks.len() {
            let Some(kept) = self.tracks.get_mut(at) else { continue };
            let Some(rule) = self.keeps.rule(kept.track) else { continue };
            let asks = rule.around.iter().filter(|around| around.on.is_none_or(|on| on == found.on) && is_one(around));
            // a project may come from anyone: a margin below zero is none
            let margins = asks.map(|around| (around.before.get().max(0), around.after.get().max(0)));
            let Some((before, after)) = margins.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1))) else {
                continue;
            };
            let from = found.start.get().saturating_sub(before);
            // as much after a long item as it is long; past the last tick, also of an instant
            let to = found.end.max(found.start).get().saturating_add(after.max(length)).saturating_add(1);
            if let Some(stretch) = kept.add((from, to), found.line) {
                self.name(at, &stretch);
            }
        }
    }

    /// It read all that starts before `time`, and [Self::found] was told of every item it made of that.
    pub fn read_to(&mut self, time: Nanos<i64>) {
        let time = time.get();
        if time == i64::MIN || self.told.is_some_and(|told| time < told.saturating_add(STEP.get())) {
            return;
        }
        self.told = Some(time);
        let behind = self.longest.clamp(BEHIND_MIN, BEHIND_MAX).get();
        for at in 0..self.tracks.len() {
            let Some(kept) = self.tracks.get_mut(at) else { continue };
            if let Some(stretch) = kept.open.take_if(|open| open.to <= time) {
                self.name(at, &stretch);
            }
            let Some(kept) = self.tracks.get_mut(at) else { continue };
            let before = self.keeps.rule(kept.track).map_or(0, |rule| rule.before_max().get());
            let mark = time.saturating_sub(behind).saturating_sub(before);
            let mark = kept.open.as_ref().map_or(mark, |open| mark.min(open.from));
            if let Err(error) = kept.judge.passed(self.place.search_floor(Tick(mark))) {
                self.refused(at, &error);
            }
        }
    }

    /// Nothing new came by `now`: what was found before is named, as a next item may be long in coming. Data goes on waiting for it
    /// from where [Self::read_to] left off.
    pub fn quiet_to(&mut self, now: Nanos<i64>) {
        for at in 0..self.tracks.len() {
            let Some(kept) = self.tracks.get_mut(at) else { continue };
            if let Some(stretch) = kept.open.take_if(|open| open.to <= now.get()) {
                self.name(at, &stretch);
            }
        }
    }

    /// It is done with the run: no data waits for it any more.
    pub fn finished(mut self) {
        for at in 0..self.tracks.len() {
            if let Some(stretch) = self.tracks.get_mut(at).and_then(|kept| kept.open.take()) {
                self.name(at, &stretch);
            }
        }
        self.tracks.into_iter().for_each(|kept| kept.judge.finished());
    }

    /// Has the store keep `stretch` of the track at `at`.
    fn name(&mut self, at: usize, stretch: &Stretch) {
        let Some(kept) = self.tracks.get(at) else { return };
        let span = TickSpan::new(Tick(stretch.from), Tick(stretch.to)).expect("a stretch ends past its start");
        // a stretch outside what the tracks count holds nothing to keep
        let Some(span) = self.place.ticks(span) else { return };
        // the store counts what of it was gone, and what there was no room for
        if let Err(error) = kept.judge.keep(span, None, Some(&stretch.why)) {
            self.refused(at, &error);
        }
    }

    /// Leaves in the log, once, that the store refused what it was told of the track at `at`.
    fn refused(&mut self, at: usize, error: &StoreError) {
        if core::mem::replace(&mut self.is_refused, true) {
            return;
        }
        let name = self.tracks.get(at).map_or("", |kept| kept.judge.name());
        logweaver_marks::warn!(
            name: "keep.refused",
            "what {reader} found is not kept: {error}",
            reader: str = clip(name),
            error: str = Text::format(format_args!("{error}")).as_str()
        );
    }
}

impl Kept {
    /// Adds the ticks `from` up to `to` for the item `line`; the stretch before, when they are none of it or it is long enough.
    fn add(&mut self, (from, to): (i64, i64), line: &str) -> Option<Stretch> {
        if let Some(open) = &mut self.open {
            let joined = (open.from.min(from), open.to.max(to));
            let touches = from <= open.to && to >= open.from;
            if touches && (joined == (open.from, open.to) || joined.1.saturating_sub(joined.0) <= STRETCH_MAX.get()) {
                (open.from, open.to) = joined;
                return None;
            }
        }
        let why = line.get(..line.floor_char_boundary(WHY_MAX)).unwrap_or(line).to_owned();
        self.open.replace(Stretch { from, to, why })
    }
}
