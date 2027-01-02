//! The numbers of many sources over a range, each as the steps its items make: a number holds until the next item, the end of
//! its recording, or a gap, as [numbers_at](super::numbers_at) reads it at one time (FILE-35).

use super::held::{Found, PlacedRun, Precedence};
use super::numbers::Fields;
use super::{Held, NumberPick, Opened, Reply, TrackHost, marks, tick, ticks, time, too_many, unread};
use core::cell::OnceCell;
use core::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{RunId, SessionTime, SourceRefOwned, TimeRange};
use sw_capture::Tick;
use sw_reader::{ItemColumns, PlacedItem};
use wire_weaver::call::{CallError, Error};
use ww_si::Count;
use ww_si::units::Item;

/// How often a read looks whether it is to stop, in items.
const STOP_EVERY: u32 = 1_024;

/// What of the sources is read.
#[derive(Clone, Copy, Debug)]
pub struct Within<'a> {
    /// The recording it reads; `None` for every one that has a source.
    pub run: Option<RunId>,
    /// The times it reads.
    pub range: TimeRange,
    /// The most items it reads; with more, it reads none.
    pub items_max: Count<Item, u32>,
    /// Set by the caller to stop it.
    pub stop: &'a AtomicBool,
}

impl Within<'_> {
    /// Looks before the item numbered `nth` of a track, from 0, whether the read is to stop: at the first and then now and again.
    ///
    /// # Errors
    ///
    /// Unavailable once it is told to stop.
    fn go_on(&self, nth: u32) -> Reply<()> {
        if nth.is_multiple_of(STOP_EVERY) && self.stop.load(Ordering::Relaxed) {
            return Err(Error::unavailable("the read was stopped".to_owned()).into());
        }
        Ok(())
    }
}

/// A number that holds over a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step<'n> {
    /// The place of its source in the list asked for.
    pub place: usize,
    /// Which of two recordings that say a number of an item of the same start counts: the greater.
    pub precedence: Precedence,
    /// When its item started, which may be before the range.
    pub since: SessionTime,
    /// From when on it holds, in the range.
    pub from: SessionTime,
    /// The first time after it.
    pub until: SessionTime,
    /// The number.
    pub number: f64,
    /// The symbol of its unit; empty where the track tells none.
    pub unit: &'n str,
}

/// Hands every step of `wanted` in the range of `within` to `take`: those of a source in one recording in order of time. Tells how
/// many items it read. A track that does not read is logged and left out.
///
/// # Errors
///
/// [sw_capture_api::CaptureError::Limit] for more items than `within` allows, before any is read; unavailable once it is told to
/// stop; an internal error when the store does not read.
pub fn steps_of(
    session: &impl TrackHost,
    (wanted, within): (&[(SourceRefOwned, NumberPick)], &Within<'_>),
    mut take: impl FnMut(Step<'_>),
) -> Reply<Count<Item, u32>> {
    let mut held = Held::of(session)?;
    let runs = runs_in(session, &mut held, within)?;
    let tracks = tracks_of(&held, &runs, wanted);
    let read = counted(&tracks, within)?;
    for (track, picks) in &tracks {
        track.steps((picks, within), &mut take)?;
    }
    Ok(read)
}

/// The recordings `within` reads, each with its place in the list of the session. One that does not read is logged and left out.
fn runs_in(session: &impl TrackHost, held: &mut Held, within: &Within<'_>) -> Reply<Vec<(usize, PlacedRun)>> {
    let mut runs = Vec::new();
    for (recording, run) in held.runs_from(None)?.into_iter().enumerate() {
        let is_read = within.run.is_none_or(|of| run.id == of) && run.outside(tick(within.range.start)) != Some(super::NoNumbers::Ended);
        if !is_read {
            continue;
        }
        match held.place(session, run) {
            Ok(placed) => runs.push((recording, placed)),
            Err(error) => marks::not_read(&error),
        }
    }
    Ok(runs)
}

/// The tracks of `runs` that say a number of `wanted`, each with those it says. One that does not open is left out.
fn tracks_of<'a>(held: &Held, runs: &'a [(usize, PlacedRun)], wanted: &'a [(SourceRefOwned, NumberPick)]) -> Vec<(Track<'a>, Picks<'a>)> {
    let mut tracks = Vec::new();
    for (recording, run) in runs {
        for found in &run.found {
            let picks: Picks<'_> = picks_of(found, wanted).collect();
            if !picks.is_empty()
                && let Ok(track) = Track::open(held, (run, found), *recording)
            {
                tracks.push((track, picks));
            }
        }
    }
    tracks
}

/// The numbers wanted of one track, each with its place in the list asked for.
type Picks<'w> = Vec<(usize, &'w NumberPick)>;

/// Which of `wanted` are of the track `found`, each with its place.
fn picks_of<'w>(found: &Found, wanted: &'w [(SourceRefOwned, NumberPick)]) -> impl Iterator<Item = (usize, &'w NumberPick)> {
    let source = found.source().cloned();
    let of_track = move |(_, (own, _)): &(usize, &(SourceRefOwned, NumberPick))| source.as_ref() == Some(own);
    wanted.iter().enumerate().filter(of_track).map(|(place, (_, pick))| (place, pick))
}

/// How many items `tracks` have in the range, the one in effect at its start among them.
fn counted(tracks: &[(Track<'_>, Picks<'_>)], within: &Within<'_>) -> Reply<Count<Item, u32>> {
    let range = ticks(within.range);
    let mut items = 0_u64;
    for (track, _) in tracks {
        let starts = track.opened.reader.count(&range).map_err(|error| unread(&error))?;
        items = items.saturating_add(starts.get()).saturating_add(1);
    }
    let read = u32::try_from(items).ok().filter(|items| *items <= within.items_max.get());
    let max = usize::try_from(within.items_max.get()).unwrap_or(usize::MAX);
    read.map(Count::new).ok_or_else(|| CallError::Api(too_many(max)))
}

/// A track to read steps of.
struct Track<'a> {
    opened: Opened<'a>,
    precedence: Precedence,
    /// Over which times nothing is known, on the session's clock.
    gaps: Vec<(Tick, Option<Tick>)>,
    /// The last time its recording holds; `None` where nobody says it ended.
    last: Option<Tick>,
}

impl<'a> Track<'a> {
    fn open(held: &Held, (run, found): (&'a PlacedRun, &'a Found), recording: usize) -> Reply<Self> {
        let source = run.source(found).ok_or_else(|| super::unknown(sw_api_types::LookupError::UnknownTrack))?;
        let place = held.clock_place(found)?;
        let opened = Opened::open(found, (source, place), run.written.as_ref())?;
        let last = opened.ended(run, found);
        Ok(Self {
            gaps: held.gaps(found, place),
            last,
            opened,
            precedence: held.precedence(found, recording),
        })
    }

    /// Hands the steps of the items in the range of `within` to `take`, one for each of `picks`.
    fn steps(&self, (picks, within): (&[(usize, &NumberPick)], &Within<'_>), take: &mut impl FnMut(Step<'_>)) -> Reply<()> {
        let range = ticks(within.range);
        let reader = &self.opened.reader;
        let columns = OnceCell::new();
        let mut tell = |item: &PlacedItem, next: Tick| {
            let holds = self.holds(item, next, &range);
            self.tell((item, &holds), (picks, &columns), take);
        };
        // a track without an item in the range looks too
        within.go_on(0)?;
        let mut held = reader.last_at(range.start).map_err(|error| unread(&error))?;
        // the one in effect at the start is read already
        let after = Tick(range.start.0.saturating_add(1))..range.end;
        for (item, nth) in reader.items(&after).map_err(|error| unread(&error))?.zip(1_u32..) {
            within.go_on(nth)?;
            let item = item.map_err(|error| unread(&error))?;
            if let Some(before) = held.replace(item) {
                let next = held.as_ref().map_or(range.end, |item| item.start);
                tell(&before, next);
            }
        }
        if let Some(last) = held {
            tell(&last, range.end);
        }
        Ok(())
    }

    /// Hands the numbers `picks` of `item` to `take`, a step for each time of `holds`. The track has the fields `columns`.
    fn tell(
        &self,
        (item, holds): (&PlacedItem, &[Range<Tick>]),
        (picks, columns): (&[(usize, &NumberPick)], &OnceCell<ItemColumns>),
        take: &mut impl FnMut(Step<'_>),
    ) {
        if holds.is_empty() {
            return;
        }
        let value = self.opened.decoder.decode(item);
        let mut fields = Fields::of(self.opened.decoder, columns, &value);
        for (place, pick) in picks {
            let Some(number) = fields.number(pick) else { continue };
            for held in holds {
                take(Step {
                    place: *place,
                    precedence: self.precedence,
                    since: time(item.start),
                    from: time(held.start),
                    until: time(held.end),
                    number: number.number,
                    unit: &number.unit,
                });
            }
        }
    }

    /// When `item` is in effect within `range`, the next one starting at `next`: a gap splits it, and the end of the recording
    /// ends it. At its own start an item always is.
    fn holds(&self, item: &PlacedItem, next: Tick, range: &Range<Tick>) -> Vec<Range<Tick>> {
        let after_start = Tick(item.start.0.saturating_add(1));
        let end = self.last.map_or(range.end, |last| Tick(last.0.saturating_add(1)));
        let mut until = next.min(range.end).min(end);
        if self.opened.reader.missing_after(item).is_some() {
            until = until.min(after_start);
        }
        let mut holds = Vec::with_capacity(1);
        let mut from = item.start;
        let of_item = self.gaps.iter().skip(self.gaps.partition_point(|(start, _)| *start < item.start));
        for (gap, to) in of_item.take_while(|(start, _)| *start < until) {
            holds.push(from..(*gap).max(after_start));
            from = to.unwrap_or(until).max(from);
        }
        holds.push(from..until);
        let inside = holds.into_iter().map(|held| held.start.max(range.start)..held.end.min(until));
        inside.filter(|held| held.start < held.end).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::placed;

    /// Reads a short track up to `end`, or until `stop` is seen.
    fn read(stop: bool, end: i64) -> Reply<()> {
        let placed = placed(3);
        let opened = Opened::new(&placed).expect("readable");
        let track = Track {
            opened,
            precedence: Precedence::of_place(0),
            gaps: Vec::new(),
            last: None,
        };
        let stop = AtomicBool::new(stop);
        let range = TimeRange { start: time(Tick(0)), end: time(Tick(end)) };
        let within = Within { run: None, range, items_max: Count::new(10), stop: &stop };
        track.steps((&[], &within), &mut |_: Step<'_>| {})
    }

    #[test]
    fn a_read_of_a_short_track_stops_too() {
        read(false, 10).expect("nobody stops it");
        assert!(matches!(read(true, 10), Err(CallError::Unavailable(_))), "it was told to stop");
    }

    #[test]
    fn a_read_without_an_item_in_its_range_stops_too() {
        read(false, 1).expect("nobody stops it");
        assert!(matches!(read(true, 1), Err(CallError::Unavailable(_))), "it was told to stop");
    }
}
