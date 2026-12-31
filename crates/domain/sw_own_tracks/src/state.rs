//! What waits to be sent: the tracks by name, the values of each, and what was dropped.

use crate::series::{Block, Pace, Run, samples};
use crate::{LogError, Samples, Unit, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use sw_api_types::cut_text;
use sw_capture_api::{MADE_VALUES_MAX, NAME_MAX, TrackKind, VALUE_TEXT_MAX};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most names of one program.
pub const NAMES_MAX: usize = 256;

/// The track of a program's lines, where it is also told of samples that are missing.
pub const LINES: &str = "log";

/// What a track is made with.
#[derive(Debug)]
pub(crate) struct Head {
    pub(crate) name: String,
    pub(crate) unit: Unit,
    pub(crate) holds: Holds,
}

/// How the values of a track lie in time.
#[derive(Debug)]
pub(crate) enum Holds {
    /// Each at a time of its own.
    Values(TrackKind),
    /// Samples at a rate.
    Series(Pace),
}

/// One value as it goes on a track.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Told {
    /// In the unit of the track.
    Number(f64),
    Text(String),
}

/// What waits of a track.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    /// A value at its time on the program's clock.
    Value(Nanos<i64>, Told),
    /// Samples of one call.
    Block(Block),
    /// What is missing: when, in words, and how many values.
    Note(Nanos<i64>, String, Count<Item, u64>),
}

impl Piece {
    /// How many numbers and texts it is.
    pub(crate) fn size(&self) -> Count<Item, u64> {
        match self {
            Self::Value(..) | Self::Note(..) => Count::new(1),
            Self::Block(block) => size_of(&block.values),
        }
    }

    /// How many values of the program are in it.
    fn values(&self) -> Count<Item, u64> {
        if matches!(self, Self::Note(..)) {
            Count::new(0)
        } else {
            self.size()
        }
    }

    /// How many values its track misses without it.
    fn misses(&self) -> Count<Item, u64> {
        if let Self::Note(_, _, count) = self { *count } else { self.size() }
    }
}

/// `of` each of `pieces` together.
fn sum(pieces: &[Piece], of: impl Fn(&Piece) -> Count<Item, u64>) -> Count<Item, u64> {
    pieces.iter().fold(Count::new(0), |held, piece| more(held, of(piece)))
}

/// How many numbers `values` are.
fn size_of(values: &[f64]) -> Count<Item, u64> {
    Count::new(u64::try_from(values.len()).unwrap_or(u64::MAX))
}

/// What a call puts on a track.
pub(crate) enum New {
    /// A value of a track of `TrackKind`.
    Value(TrackKind, Value),
    Samples(Samples),
}

impl New {
    /// How many values it is.
    fn size(&self) -> Count<Item, u64> {
        match self {
            Self::Value(..) => Count::new(1),
            Self::Samples(samples) => size_of(&samples.values),
        }
    }
}

/// The values a track misses since the last one it got.
#[derive(Debug)]
struct Missing {
    since: Nanos<i64>,
    count: Count<Item, u64>,
}

/// A track of the program.
#[derive(Debug)]
struct Track {
    head: Arc<Head>,
    waiting: VecDeque<Piece>,
    /// When its last value is, kept or not.
    last: Option<Nanos<i64>>,
    /// When the last piece it kept is: the app refuses one before it.
    kept: Option<Nanos<i64>>,
    /// The samples of a series.
    run: Option<Run>,
    missing: Option<Missing>,
}

/// The pieces of one track that go in one call.
#[derive(Debug)]
pub(crate) struct Load {
    /// The track's place in the list.
    pub(crate) nth: usize,
    pub(crate) head: Arc<Head>,
    /// Values, or a single block.
    pub(crate) pieces: Vec<Piece>,
}

impl Load {
    fn size(&self) -> Count<Item, u64> {
        sum(&self.pieces, Piece::size)
    }

    /// How many values of the program are in it.
    pub(crate) fn values(&self) -> Count<Item, u64> {
        sum(&self.pieces, Piece::values)
    }
}

/// The tracks and what waits of them.
#[derive(Debug, Default)]
pub(crate) struct Waiting {
    tracks: Vec<Track>,
    names: BTreeMap<String, usize>,
    /// How many numbers and texts wait.
    pub(crate) held: Count<Item, u64>,
    /// How many were dropped since the program began.
    pub(crate) dropped: Count<Item, u64>,
}

impl Waiting {
    /// Checks that `new` fits the track `name` and makes it where there is none: its place.
    pub(crate) fn track(&mut self, name: &str, new: &New) -> Result<usize, LogError> {
        let name = name.trim();
        if let Some(nth) = self.names.get(name) {
            let head = self.tracks.get(*nth).map(|track| &track.head);
            head.map_or(Ok(()), |head| fits(head, new))?;
            return Ok(*nth);
        }
        if name.is_empty() || name.len() > NAME_MAX {
            return Err(LogError::Name(name.to_owned()));
        }
        if self.tracks.len() >= NAMES_MAX {
            return Err(LogError::TooManyNames);
        }
        let (unit, holds) = match new {
            New::Value(kind, value) => (unit_of(value)?, Holds::Values(*kind)),
            New::Samples(samples) => (samples.unit.clone(), Holds::Series(Pace::of(name, samples)?)),
        };
        let head = Arc::new(Head { name: name.to_owned(), unit, holds });
        self.tracks.push(Track {
            head,
            waiting: VecDeque::new(),
            last: None,
            kept: None,
            run: None,
            missing: None,
        });
        let nth = self.tracks.len() - 1;
        self.names.insert(name.to_owned(), nth);
        Ok(nth)
    }

    /// Whether less than `max` waits. One call goes past it, so an array of any length is taken whole.
    pub(crate) fn has_room(&self, max: Count<Item, u64>) -> bool {
        self.held.get() < max.get()
    }

    /// Refuses the time `at` for a value of the track `nth` that has a later one.
    pub(crate) fn goes_after(&self, nth: usize, at: Nanos<i64>) -> Result<(), LogError> {
        let Some(track) = self.tracks.get(nth) else { return Ok(()) };
        let is_late = track.run.is_none() && track.last.is_some_and(|last| at.get() < last.get());
        if is_late {
            Err(LogError::Order(track.head.name.clone()))
        } else {
            Ok(())
        }
    }

    /// Puts `new` on the track `nth`, which [Self::track] found, or counts it as dropped where it is not `kept`.
    pub(crate) fn put(&mut self, nth: usize, new: New, times: (Option<Nanos<i64>>, Nanos<i64>), kept: bool) -> Result<(), LogError> {
        let Some(track) = self.tracks.get_mut(nth) else { return Ok(()) };
        let size = new.size();
        let pieces = track.pieces(new, times, kept)?;
        if !kept {
            self.dropped = more(self.dropped, size);
            return Ok(());
        }
        if let Some(first) = pieces.first().map(at_of)
            && let Some(missing) = track.missing.take()
        {
            self.tell(nth, &missing, first);
        }
        for piece in pieces {
            self.held = more(self.held, piece.size());
            if let Some(track) = self.tracks.get_mut(nth) {
                track.keep(piece);
            }
        }
        Ok(())
    }

    /// Says on the track `nth`, or on the one of lines for a series, what is missing before `until`.
    fn tell(&mut self, nth: usize, missing: &Missing, until: Nanos<i64>) {
        let Some(track) = self.tracks.get(nth) else { return };
        let is_series = matches!(track.head.holds, Holds::Series(_));
        let text = told(missing, is_series.then_some(track.head.name.as_str()));
        let nth = if is_series {
            let line = New::Value(TrackKind::Points, Value::Text(String::new()));
            // no room for one more name, or a series is called so: the gap itself still shows
            let Ok(lines) = self.track(LINES, &line) else { return };
            lines
        } else {
            nth
        };
        let Some(track) = self.tracks.get_mut(nth) else { return };
        let at = missing.since.get().min(until.get());
        let at = Nanos::new(track.kept.map_or(at, |kept| at.max(kept.get())));
        track.last = Some(track.last.map_or(at, |last| Nanos::new(at.get().max(last.get()))));
        track.keep(Piece::Note(at, text, missing.count));
        self.held = more(self.held, Count::new(1));
    }

    /// Says on every track what it misses, at the earliest at `from`: the app is there again, or the program ends.
    pub(crate) fn tell_all(&mut self, from: Nanos<i64>) {
        for nth in 0..self.tracks.len() {
            let missing = self.tracks.get_mut(nth).and_then(|track| track.missing.take());
            if let Some(missing) = missing {
                let since = Nanos::new(missing.since.get().max(from.get()));
                self.tell(nth, &Missing { since, ..missing }, since);
            }
        }
    }

    /// Takes what goes next: of each track the pieces of one call.
    pub(crate) fn take(&mut self) -> Vec<Load> {
        let mut loads = Vec::new();
        for (track, nth) in self.tracks.iter_mut().zip(0..) {
            let count = match track.head.holds {
                Holds::Values(_) => track.waiting.len().min(MADE_VALUES_MAX),
                Holds::Series(_) => track.waiting.len().min(1),
            };
            if count > 0 {
                let pieces = track.waiting.drain(..count).collect();
                loads.push(Load { nth, head: track.head.clone(), pieces });
            }
        }
        let taken = loads.iter().map(|load| load.size().get()).sum();
        self.held = Count::new(self.held.get().saturating_sub(taken));
        loads
    }

    /// Puts `load` back where it was taken from: it did not reach the app.
    pub(crate) fn put_back(&mut self, load: Load) {
        self.held = more(self.held, load.size());
        if let Some(track) = self.tracks.get_mut(load.nth) {
            load.pieces.into_iter().rev().for_each(|piece| track.waiting.push_front(piece));
        }
    }

    /// Counts `load` as dropped.
    pub(crate) fn drop_load(&mut self, load: &Load) {
        self.dropped = more(self.dropped, load.values());
        if let (Some(track), Some(first)) = (self.tracks.get_mut(load.nth), load.pieces.first()) {
            track.miss(at_of(first), sum(&load.pieces, Piece::misses));
            // what comes after it says its time
            if let Some(Piece::Block(next)) = track.waiting.front_mut() {
                next.follows = false;
            } else if let Some(run) = &mut track.run {
                run.skip(Count::new(0));
            }
        }
    }

    /// Drops all that waits: the tracks it was for are over.
    pub(crate) fn drop_all(&mut self) {
        loop {
            let loads = self.take();
            if loads.is_empty() {
                break;
            }
            loads.iter().for_each(|load| self.drop_load(load));
        }
        self.tracks.iter_mut().for_each(|track| track.kept = None);
    }

    /// Puts the line `text` on the track of lines at `now`.
    pub(crate) fn say(&mut self, text: String, now: Nanos<i64>) -> Result<(), LogError> {
        let line = New::Value(TrackKind::Points, Value::Text(text));
        let nth = self.track(LINES, &line)?;
        self.put(nth, line, (None, now), true)
    }
}

impl Track {
    /// `new` as pieces of this track, at the first of `times` where given, else at the second, which is now. Where it is not
    /// `kept`, the track notes what it misses.
    fn pieces(&mut self, new: New, (given, now): (Option<Nanos<i64>>, Nanos<i64>), kept: bool) -> Result<Vec<Piece>, LogError> {
        match new {
            New::Value(_, value) => {
                let told = told_in(&self.head, value)?;
                let at = match (given, self.last) {
                    (Some(at), Some(last)) if at.get() < last.get() => return Err(LogError::Order(self.head.name.clone())),
                    (Some(at), _) => at,
                    // another thread took its time first
                    (None, last) => Nanos::new(last.map_or(now.get(), |last| last.get().max(now.get()))),
                };
                self.last = Some(at);
                if !kept {
                    self.miss(at, Count::new(1));
                    return Ok(Vec::new());
                }
                Ok(vec![Piece::Value(at, told)])
            }
            New::Samples(new) => self.blocks(&new, (given, now), kept),
        }
    }

    /// [Self::pieces] of samples.
    fn blocks(&mut self, new: &Samples, times: (Option<Nanos<i64>>, Nanos<i64>), kept: bool) -> Result<Vec<Piece>, LogError> {
        let Holds::Series(pace) = &self.head.holds else {
            return Err(LogError::Kind(self.head.name.clone()));
        };
        let scale = self.head.unit.scale_of(&new.unit).ok_or_else(|| wrong_unit(&self.head, new.unit.text()))?;
        let count = samples(&new.values, pace.channels);
        let mut run = Run::placed(self.run.clone(), pace, (self.head.name.as_str(), count), times)?;
        let blocks = if kept {
            let scaled: Vec<f64> = new.values.iter().map(|number| number * scale).collect();
            run.cut(pace, if self.head.unit.is_same(&new.unit) { &new.values } else { &scaled })
        } else {
            run.skip(count);
            Vec::new()
        };
        self.run = Some(run);
        if !kept {
            self.miss(times.0.unwrap_or(times.1), size_of(&new.values));
        }
        Ok(blocks.into_iter().map(Piece::Block).collect())
    }

    /// Lets `piece` wait after the others.
    fn keep(&mut self, piece: Piece) {
        self.kept = Some(at_of(&piece));
        self.waiting.push_back(piece);
    }

    /// Notes that `count` values from `at` on are not on the track.
    fn miss(&mut self, at: Nanos<i64>, count: Count<Item, u64>) {
        let missing = self.missing.get_or_insert(Missing { since: at, count: Count::new(0) });
        missing.count = more(missing.count, count);
    }
}

/// `count` and `added` together.
pub(crate) fn more(count: Count<Item, u64>, added: Count<Item, u64>) -> Count<Item, u64> {
    Count::new(count.get().saturating_add(added.get()))
}

/// When `piece` begins.
fn at_of(piece: &Piece) -> Nanos<i64> {
    match piece {
        Piece::Value(at, _) | Piece::Note(at, ..) => *at,
        Piece::Block(block) => block.at,
    }
}

/// What a track says of `missing`; `of` names the track it is told of on another one.
fn told(missing: &Missing, of: Option<&str>) -> String {
    let count = missing.count.get();
    let values = if count == 1 { "value" } else { "values" };
    let of = of.map(|name| format!("{name}: ")).unwrap_or_default();
    format!("{of}{count} {values} dropped: Scopewright was away or slow")
}

/// Refuses `new` on the track of `head` where it holds something else.
fn fits(head: &Head, new: &New) -> Result<(), LogError> {
    match (&head.holds, new) {
        (Holds::Values(_), New::Value(_, value)) => number_of(head, value).map(|_number| ()),
        (Holds::Series(pace), New::Samples(samples)) => {
            pace.takes(&head.name, &Pace::of(&head.name, samples)?)?;
            head.unit
                .scale_of(&samples.unit)
                .map(|_scale| ())
                .ok_or_else(|| wrong_unit(head, samples.unit.text()))
        }
        (Holds::Values(_), New::Samples(_)) | (Holds::Series(_), New::Value(..)) => Err(LogError::Kind(head.name.clone())),
    }
}

/// The unit a track gets from its first value.
fn unit_of(value: &Value) -> Result<Unit, LogError> {
    match value {
        Value::Quantity(quantity) => Unit::of(quantity),
        Value::Number(_) | Value::Text(_) => Ok(Unit::plain()),
    }
}

/// `value` as a number of the track of `head`; `None` for a text.
fn number_of(head: &Head, value: &Value) -> Result<Option<f64>, LogError> {
    match value {
        Value::Text(_) => Ok(None),
        Value::Number(number) if head.unit.text().is_empty() => Ok(Some(*number)),
        Value::Number(_) => Err(wrong_unit(head, "")),
        Value::Quantity(quantity) => {
            let number = head.unit.number(quantity).ok_or_else(|| wrong_unit(head, &quantity.symbol()))?;
            Ok(Some(number))
        }
    }
}

/// `value` as it goes on the track of `head`. A number that is not finite goes as its text: the track takes finite ones.
fn told_in(head: &Head, value: Value) -> Result<Told, LogError> {
    Ok(match (number_of(head, &value)?, value) {
        (Some(number), _) if number.is_finite() => Told::Number(number),
        (Some(number), _) => Told::Text(number.to_string()),
        (None, Value::Text(text)) => Told::Text(cut_text::<VALUE_TEXT_MAX>(&text).into_inner()),
        // number_of gives a number for each of these
        (None, Value::Number(_) | Value::Quantity(_)) => return Err(LogError::Kind(head.name.clone())),
    })
}

fn wrong_unit(head: &Head, given: &str) -> LogError {
    LogError::Unit {
        name: head.name.clone(),
        given: given.to_owned(),
        track: head.unit.text().to_owned(),
    }
}

#[cfg(test)]
mod tests;
