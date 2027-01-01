//! The numbers in effect at one time on many sources, each found by the role of its device and its path there (FILE-31), or on many
//! tracks (TL-385).
//!
//! Of the recordings that hold a source, the one whose last item at or before the time is the latest counts, so a session of
//! several recordings reads as one. Of two with items of the same time it is the one that lies on top on the timeline. The
//! recordings are listed once, however many sources are asked for.

use super::clocks::Clocks;
use super::held::{Found, HeldRun, PlacedRun, Precedence};
use super::values::{Missing, effect, opened};
use super::{Held, Opened, Reply, TrackHost, marks, tick, time, too_many};
use core::cell::OnceCell;
use std::collections::HashMap;
use sw_api_types::{RunId, SessionTime, SourceRefOwned, TrackId};
use sw_capture::{Tick, Ticks};
use sw_reader::{ItemColumns, ItemDecoder, ItemNumber, ItemValue};
use wire_weaver::call::CallError;
use ww_si::units::Channel;
use ww_si::{Index, Nanos};

/// Most sources one read names.
pub const WANTED_MAX: usize = 256;
/// Most times one read names.
pub const TIMES_MAX: usize = 2_048;

/// Some numbers of the items of one source.
#[derive(Clone, Debug, PartialEq)]
pub struct NumbersWanted {
    /// The source.
    pub source: SourceRefOwned,
    /// Which numbers of an item, answered in this order.
    pub picks: Vec<NumberPick>,
}

/// Some numbers of the items of one track, whichever recordings hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackNumbersWanted {
    /// The track.
    pub track: TrackId,
    /// Which numbers of an item, answered in this order.
    pub picks: Vec<NumberPick>,
}

/// Which number of an item is wanted.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NumberPick {
    /// The one number the item is.
    Whole,
    /// The field of this name.
    Field(String),
    /// The channel of a series, 0 the first.
    Channel(Index<Channel, u16>),
}

/// What a source says at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum NumbersAt {
    /// The numbers of the last item at or before the time.
    Held(HeldNumbers),
    /// There are none.
    Missing(NoNumbers),
}

/// The numbers of an item in effect.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldNumbers {
    /// Each wanted one; `None` where the item has no such number.
    pub numbers: Vec<Option<HeldNumber>>,
    /// When the item started.
    pub since: SessionTime,
    /// How far that time may be off; `None` where nobody knows.
    pub clock_error: Option<Nanos<u64>>,
    /// When the next item is due, on a track of a pace that [numbers_of_tracks] read; `None` on any other.
    pub due: Option<SessionTime>,
}

/// A number with its unit as the track tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldNumber {
    /// The number.
    pub number: f64,
    /// The symbol of the unit it counts in, with its prefix; empty where the track tells none.
    pub unit: String,
}

/// Why a source has no numbers at a time. The later ones tell more: they win over the earlier ones of another recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoNumbers {
    /// No recording has the source.
    NoTrack,
    /// Its track does not read.
    Unreadable,
    /// Its first item comes later, or it has none.
    BeforeFirst,
    /// Its recording ended before.
    Ended,
    /// Items are missing there.
    Gap,
}

impl NumbersAt {
    /// Whether it says more than `other` of another recording: more numbers, then a later item.
    fn is_better_than(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Held(held), Self::Held(other)) => (held.found(), held.since) > (other.found(), other.since),
            (Self::Held(_), Self::Missing(_)) => true,
            (Self::Missing(_), Self::Held(_)) => false,
            (Self::Missing(why), Self::Missing(other)) => why > other,
        }
    }
}

impl HeldNumbers {
    /// How many of the wanted numbers the item has.
    fn found(&self) -> usize {
        self.numbers.iter().flatten().count()
    }
}

/// What the sources `wanted` say at `at`, in their order. It reads from disk where the project is a file: a window calls it
/// off its thread.
///
/// # Errors
///
/// More than [WANTED_MAX] sources; an internal error when the store does not read. A track that does not read says so in its
/// place.
pub fn numbers_at(session: &impl TrackHost, at: SessionTime, wanted: &[NumbersWanted]) -> Reply<Vec<NumbersAt>> {
    read_one(session, at, (Wanted::of_sources(wanted), None))
}

/// As [numbers_at], read from the recording `run` alone.
///
/// # Errors
///
/// As [numbers_at].
pub fn numbers_in(session: &impl TrackHost, run: RunId, (at, wanted): (SessionTime, &[NumbersWanted])) -> Reply<Vec<NumbersAt>> {
    read_one(session, at, (Wanted::of_sources(wanted), Some(run)))
}

/// As [numbers_at], of tracks named by themselves, each with when its next item is due.
///
/// # Errors
///
/// As [numbers_at].
pub fn numbers_of_tracks(session: &impl TrackHost, at: SessionTime, wanted: &[TrackNumbersWanted]) -> Reply<Vec<NumbersAt>> {
    read_one(session, at, (Wanted::of_tracks(wanted), None))
}

/// As [numbers_of_tracks], at each of `times`: the recordings are listed once, and each track is opened once.
///
/// # Errors
///
/// As [numbers_at], and for more than [TIMES_MAX] times.
pub fn numbers_of_tracks_at(session: &impl TrackHost, times: &[SessionTime], wanted: &[TrackNumbersWanted]) -> Reply<Vec<Vec<NumbersAt>>> {
    if times.len() > TIMES_MAX {
        return Err(CallError::Api(too_many(TIMES_MAX)));
    }
    read(session, times, (&Wanted::of_tracks(wanted), None))
}

/// What one read asks for.
struct Wanted<'w> {
    /// Which numbers each of them asks of an item.
    picks: Vec<&'w [NumberPick]>,
    /// Which of them name each source.
    by_source: HashMap<&'w SourceRefOwned, Vec<usize>>,
    /// Which of them name each track.
    by_track: HashMap<TrackId, Vec<usize>>,
}

impl<'w> Wanted<'w> {
    fn of_sources(wanted: &'w [NumbersWanted]) -> Self {
        let mut by_source: HashMap<_, Vec<usize>> = HashMap::new();
        for (index, wanted) in wanted.iter().enumerate() {
            by_source.entry(&wanted.source).or_default().push(index);
        }
        let picks = wanted.iter().map(|wanted| wanted.picks.as_slice()).collect();
        Self { picks, by_source, by_track: HashMap::new() }
    }

    fn of_tracks(wanted: &'w [TrackNumbersWanted]) -> Self {
        let mut by_track: HashMap<_, Vec<usize>> = HashMap::new();
        for (index, wanted) in wanted.iter().enumerate() {
            by_track.entry(wanted.track).or_default().push(index);
        }
        let picks = wanted.iter().map(|wanted| wanted.picks.as_slice()).collect();
        Self { picks, by_source: HashMap::new(), by_track }
    }

    /// The places of those the track `found` answers.
    fn by(&self, found: &Found) -> Vec<usize> {
        let source = found.source().and_then(|source| self.by_source.get(source));
        let track = self.by_track.get(&found.info.track.track);
        source.into_iter().chain(track).flatten().copied().collect()
    }
}

/// What the sources `wanted` say at `at`, of the recording `of` alone where there is one.
fn read_one(session: &impl TrackHost, at: SessionTime, (wanted, of): (Wanted<'_>, Option<RunId>)) -> Reply<Vec<NumbersAt>> {
    Ok(read(session, &[at], (&wanted, of))?.pop().unwrap_or_default())
}

/// As [read_one], at each of `times`.
fn read(session: &impl TrackHost, times: &[SessionTime], (wanted, of): (&Wanted<'_>, Option<RunId>)) -> Reply<Vec<Vec<NumbersAt>>> {
    if wanted.picks.len() > WANTED_MAX {
        return Err(CallError::Api(too_many(WANTED_MAX)));
    }
    let mut held = Held::of(session)?;
    let clocks = held.clocks(session)?;
    let read = |at: &SessionTime| Read {
        clocks: &clocks,
        at: tick(*at),
        said: vec![NumbersAt::Missing(NoNumbers::NoTrack); wanted.picks.len()],
        precedences: vec![None; wanted.picks.len()],
        wanted,
    };
    let mut reads: Vec<Read<'_>> = times.iter().map(read).collect();
    let runs = held.runs_from(None)?;
    for run in runs.into_iter().enumerate().filter(|(_, run)| of.is_none_or(|of| run.id == of)) {
        take_run(session, &held, run, &mut reads);
    }
    Ok(reads.into_iter().map(|read| read.said).collect())
}

/// Takes into `reads` what the tracks of `run`, at `place` in the list of the session, say. One that does not read is logged, and the
/// others still answer.
fn take_run(session: &impl TrackHost, held: &Held, (place, mut run): (usize, HeldRun), reads: &mut [Read<'_>]) {
    let (mut inside, mut outside) = (Vec::new(), Vec::new());
    for read in reads {
        match run.outside(read.at) {
            Some(why) => outside.push((read, why)),
            None => inside.push(read),
        }
    }
    // no item of it is in effect there: which sources it has is all there is to know
    if outside.iter().any(|(read, why)| read.learns_from(*why)) {
        match held.tracks(&mut run, session.describers()) {
            Ok(found) => {
                for (read, why) in &mut outside {
                    found.iter().for_each(|found| read.miss(found, *why));
                }
            }
            Err(error) => marks::not_read(&error),
        }
    }
    if inside.is_empty() {
        return;
    }
    match held.place(session, run) {
        Ok(placed) => placed.found.iter().for_each(|found| take_track(held, (&placed, found), place, &mut inside)),
        Err(error) => marks::not_read(&error),
    }
}

/// Takes into `reads` what the track `found` of `run` says, the run at `place` in the list of the session.
fn take_track(held: &Held, (run, found): (&PlacedRun, &Found), place: usize, reads: &mut [&mut Read<'_>]) {
    let wants = reads.first().map(|read| read.wanted.by(found)).unwrap_or_default();
    if wants.is_empty() {
        return;
    }
    // what does not read is logged where it fails
    let Ok((opened, shift)) = opened(held, (run, found)) else {
        reads.iter_mut().for_each(|read| read.miss(found, NoNumbers::Unreadable));
        return;
    };
    let track = OpenTrack {
        run,
        found,
        opened,
        shift,
        place,
        wants,
        columns: OnceCell::new(),
    };
    reads.iter_mut().for_each(|read| read.track(held, &track));
}

/// A track opened for the reads of several times.
struct OpenTrack<'t> {
    run: &'t PlacedRun,
    found: &'t Found,
    opened: Opened<'t>,
    /// The ticks from its clock to the session's.
    shift: Ticks,
    /// The place of its run in the list of the session.
    place: usize,
    /// The places of the wanted it answers.
    wants: Vec<usize>,
    /// What its fields are, once one was asked for.
    columns: OnceCell<ItemColumns>,
}

/// One read of many sources.
struct Read<'w> {
    clocks: &'w Clocks,
    at: Tick,
    wanted: &'w Wanted<'w>,
    /// What each of `wanted` says so far.
    said: Vec<NumbersAt>,
    /// That of the recording whose item says it.
    precedences: Vec<Option<Precedence>>,
}

impl Read<'_> {
    /// Whether a recording with nothing at the time, for `why`, says more than what is known of one of the wanted.
    fn learns_from(&self, why: NoNumbers) -> bool {
        self.said.iter().any(|said| NumbersAt::Missing(why).is_better_than(said))
    }

    /// Notes that the track `found` has nothing at the time, for `why`.
    fn miss(&mut self, found: &Found, why: NoNumbers) {
        for index in self.wanted.by(found) {
            self.say((index, None), NumbersAt::Missing(why));
        }
    }

    /// Takes what `track` says.
    fn track(&mut self, held: &Held, track: &OpenTrack<'_>) {
        let OpenTrack { found, opened, .. } = track;
        // what does not read is logged where it fails
        let item = match effect(held, (track.run, found), (opened, track.shift), self.at) {
            Ok(Ok(item)) => item,
            Ok(Err(missing)) => return self.miss(found, missing.into()),
            Err(_) => return self.miss(found, NoNumbers::Unreadable),
        };
        let own = Tick(item.start.0.saturating_sub(track.shift.0));
        let clock_error = self.clocks.error(found, (own, item.start));
        let is_due_asked = found.paced && self.wanted.by_track.contains_key(&found.info.track.track);
        // a pace that does not read is one nobody knows
        let due = is_due_asked.then(|| opened.reader.due(&item).ok().flatten()).flatten().map(time);
        let value = opened.decoder.decode(&item);
        let mut fields = Fields::of(opened.decoder, &track.columns, &value);
        let precedence = Some(held.precedence(found, track.place));
        for index in &track.wants {
            let Some(picks) = self.wanted.picks.get(*index) else { continue };
            let numbers = picks.iter().map(|pick| fields.number(pick)).collect();
            let held = HeldNumbers { numbers, since: time(item.start), clock_error, due };
            self.say((*index, precedence), NumbersAt::Held(held));
        }
    }

    /// Notes what a recording `says` of the wanted source at `place`, where it says more than what is known, or as much and has the
    /// greater `precedence`.
    fn say(&mut self, (place, precedence): (usize, Option<Precedence>), says: NumbersAt) {
        let Some((said, had)) = self.said.get_mut(place).zip(self.precedences.get_mut(place)) else {
            return;
        };
        if says.is_better_than(said) || (precedence > *had && !said.is_better_than(&says)) {
            (*said, *had) = (says, precedence);
        }
    }
}

impl From<Missing> for NoNumbers {
    fn from(missing: Missing) -> Self {
        match missing {
            Missing::Empty | Missing::BeforeFirst(_) => Self::BeforeFirst,
            Missing::Ended(_) => Self::Ended,
            Missing::Gap(..) => Self::Gap,
        }
    }
}

/// The numbers of one item. Its fields are taken apart once, and only when one is asked for.
pub(super) struct Fields<'a> {
    decoder: &'a ItemDecoder,
    /// What the fields of its track are: the same for every item of it.
    columns: &'a OnceCell<ItemColumns>,
    value: &'a ItemValue<'a>,
    /// The number of each of them.
    numbers: Option<Vec<Option<ItemNumber<'a>>>>,
}

impl<'a> Fields<'a> {
    /// Those of `value`, an item `decoder` told, whose track has the fields `columns`: empty until one is asked for.
    pub(super) fn of(decoder: &'a ItemDecoder, columns: &'a OnceCell<ItemColumns>, value: &'a ItemValue<'a>) -> Self {
        Self { decoder, columns, value, numbers: None }
    }

    /// The number `pick` names; `None` where the item has none there, or an infinite one.
    pub(super) fn number(&mut self, pick: &NumberPick) -> Option<HeldNumber> {
        let number = match pick {
            NumberPick::Whole => self.value.whole_number().map(told)?,
            NumberPick::Channel(channel) => self.value.channel(*channel).map(told)?,
            NumberPick::Field(name) => self.field(name)?,
        };
        number.number.is_finite().then_some(number)
    }

    /// The number of the field `name`: one its type declares, else one the item tells of itself.
    fn field(&mut self, name: &str) -> Option<HeldNumber> {
        let columns = self.columns.get_or_init(|| self.decoder.fields());
        let numbers = self.numbers.get_or_insert_with(|| columns.numbers(self.value));
        let mut declared = columns.columns().iter().zip(numbers);
        if let Some((_, Some(number))) = declared.find(|(column, _)| column.name == name) {
            return Some(told(number.clone()));
        }
        let told = self.value.told_cells();
        let (_, cell) = told.iter().find(|(told, _)| *told == name)?;
        Some(HeldNumber { number: cell.number()?, unit: String::new() })
    }
}

fn told(number: ItemNumber<'_>) -> HeldNumber {
    HeldNumber { number: number.number, unit: number.unit.into_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(since: i64, numbers: &[Option<f64>]) -> NumbersAt {
        let number = |number: f64| HeldNumber { number, unit: String::new() };
        NumbersAt::Held(HeldNumbers {
            numbers: numbers.iter().map(|found| found.map(number)).collect(),
            since: time(Tick(since)),
            clock_error: None,
            due: None,
        })
    }

    #[test]
    fn the_recording_with_the_number_and_the_latest_item_counts() {
        assert!(held(9, &[Some(1.0)]).is_better_than(&held(5, &[Some(2.0)])), "the later item");
        assert!(held(5, &[Some(1.0)]).is_better_than(&held(9, &[None])), "a track without the number is another one");
        assert!(held(5, &[None]).is_better_than(&NumbersAt::Missing(NoNumbers::Gap)));
        assert!(!NumbersAt::Missing(NoNumbers::Ended).is_better_than(&NumbersAt::Missing(NoNumbers::Gap)));
    }
}
