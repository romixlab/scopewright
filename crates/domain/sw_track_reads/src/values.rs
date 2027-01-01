//! What many tracks say at one time (TL-382): the value in effect on each, as its lane shows it at the playhead, or why
//! there is none. The tracks of a run are listed once and its relations read once, however many of them are asked for.

use super::held::{Found, PlacedRun};
use super::items::{ENVELOPE_JSON_MAX, ITEM_FRAME_JSON, json_len};
use super::{Held, Opened, Reply, TrackHost, marks, name, page_limit, sure, tick, time, unknown, unread};
use std::collections::{BTreeMap, BTreeSet};
use sw_actors::clipped;
use sw_api_types::{LookupError, RunId, TrackId, TrackRef};
use sw_capture::{Tick, Ticks};
use sw_capture_api::{
    HeldValueOwned, ITEM_LINE_MAX, ItemPlace, READ_REPLY_MAX, TrackKind, TrackValueOwned, Uncertainty, VALUES_PAGE_MAX, ValueAtOwned,
    ValueNumberOwned, ValuesPageOwned, ValuesQueryOwned,
};
use sw_reader::{ALL_TIME, ItemNumber, PlacedItem};
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// Bytes a track that is gone takes as JSON, at most.
const GONE_JSON: usize = 256;
/// Bytes the uncertainty of a number takes as JSON, at most.
const UNCERTAINTY_JSON: usize = 192;

/// What the tracks `query` names say at its time, or every track of the session, a page at a time.
///
/// # Errors
///
/// An invalid argument for a limit of 0, a [LookupError] for a cursor that is no track of the list, an internal error
/// when the store does not read. A track that does not read says so in its place.
pub fn values_at(session: &impl TrackHost, query: &ValuesQueryOwned) -> Reply<ValuesPageOwned> {
    let limit = page_limit(0, query.limit, VALUES_PAGE_MAX)?;
    let held = Held::of(session)?;
    let page = Page::new(limit, tick(query.at));
    if query.tracks.is_empty() {
        every(session, held, (query.after, page))
    } else {
        named(session, held, (&query.tracks, query.after, page))
    }
}

/// The values of every track after `after`, in the order `tracks` lists them.
fn every(session: &impl TrackHost, mut held: Held, (after, mut page): (Option<TrackRef>, Page)) -> Reply<ValuesPageOwned> {
    // the cursor, until it is reached
    let mut skipping = after;
    for run in held.runs_from(after)? {
        let placed = match held.place(session, run) {
            Ok(placed) => placed,
            Err(error) => {
                // the other runs still answer
                marks::not_read(&error);
                if skipping.is_some() {
                    return Err(unknown(LookupError::UnknownTrack));
                }
                continue;
            }
        };
        let mut found = placed.found.iter();
        if let Some(after) = skipping.take() {
            found
                .by_ref()
                .find(|found| found.info.track == after)
                .ok_or_else(|| unknown(LookupError::UnknownTrack))?;
        }
        for found in found {
            page.take(&held, (&placed, found));
            if page.more {
                return Ok(page.finish());
            }
        }
    }
    Ok(page.finish())
}

/// The values of `tracks` after `after`, in their order, each once.
fn named(
    session: &impl TrackHost,
    mut held: Held,
    (tracks, after, mut page): (&[TrackRef], Option<TrackRef>, Page),
) -> Reply<ValuesPageOwned> {
    let from = match after {
        Some(after) => {
            let at = tracks.iter().position(|track| *track == after);
            at.ok_or_else(|| unknown(LookupError::UnknownTrack))?.saturating_add(1)
        }
        None => 0,
    };
    let mut seen: BTreeSet<(RunId, TrackId)> = tracks.iter().take(from).map(|track| (track.run, track.track)).collect();
    let mut runs: BTreeMap<RunId, _> = held.runs_from(None)?.into_iter().map(|run| (run.id, run)).collect();
    let mut placed: BTreeMap<RunId, Option<PlacedRun>> = BTreeMap::new();
    for track in tracks.iter().skip(from) {
        if !seen.insert((track.run, track.track)) {
            continue;
        }
        let run = placed.entry(track.run).or_insert_with(|| {
            let placed = held.place(session, runs.remove(&track.run)?);
            placed.map_err(|error| marks::not_read(&error)).ok()
        });
        let found = run.as_ref().and_then(|run| Some((run, run.found.iter().find(|found| found.info.track == *track)?)));
        match found {
            Some(found) => page.take(&held, found),
            None => page.miss(*track),
        }
        if page.more {
            break;
        }
    }
    Ok(page.finish())
}

/// The values of a page so far.
struct Page {
    at: Tick,
    limit: usize,
    values: Vec<TrackValueOwned>,
    gone: Vec<TrackRef>,
    /// The last track answered.
    last: Option<TrackRef>,
    /// Bytes of JSON left.
    room: usize,
    /// A track that belongs on the next page was seen.
    more: bool,
}

impl Page {
    fn new(limit: usize, at: Tick) -> Self {
        Self {
            at,
            limit,
            values: Vec::new(),
            gone: Vec::new(),
            last: None,
            room: READ_REPLY_MAX - ENVELOPE_JSON_MAX,
            more: false,
        }
    }

    /// Takes what the track `found` of `run` says, or notes that it has no room.
    fn take(&mut self, held: &Held, (run, found): (&PlacedRun, &Found)) {
        if self.is_full() {
            self.more = true;
            return;
        }
        // what does not read is logged where it fails
        let value = value_of(held, (run, found), self.at).unwrap_or(ValueAtOwned::Unreadable);
        let info = &found.info;
        let value = TrackValueOwned {
            track: info.track,
            name: info.name.clone(),
            kind: info.kind,
            value,
        };
        let size = json_size(&value);
        if self.reserve(info.track, size) {
            self.values.push(value);
        }
    }

    /// Takes a track that is not there, or notes that it has no room.
    fn miss(&mut self, track: TrackRef) {
        if self.is_full() {
            self.more = true;
        } else if self.reserve(track, GONE_JSON) {
            self.gone.push(track);
        }
    }

    fn is_full(&self) -> bool {
        self.values.len().saturating_add(self.gone.len()) >= self.limit
    }

    /// Whether the answer of `track`, of `size` bytes, still fits.
    fn reserve(&mut self, track: TrackRef, size: usize) -> bool {
        match self.room.checked_sub(size) {
            Some(room) => {
                self.room = room;
                self.last = Some(track);
                true
            }
            None => {
                self.more = true;
                false
            }
        }
    }

    fn finish(self) -> ValuesPageOwned {
        ValuesPageOwned {
            values: MaxLen::new(self.values).expect("at most VALUES_PAGE_MAX"),
            gone: MaxLen::new(self.gone).expect("at most VALUES_PAGE_MAX"),
            next: self.last.filter(|_| self.more),
        }
    }
}

/// The bytes `value` takes as JSON, at most.
fn json_size(value: &TrackValueOwned) -> usize {
    let number = |number: &ValueNumberOwned| json_len(&number.unit) + number.uncertainty.map_or(0, |_| UNCERTAINTY_JSON);
    let texts = match &value.value {
        ValueAtOwned::Held(held) => json_len(&held.line) + held.number.as_ref().map_or(0, number),
        _ => 0,
    };
    ITEM_FRAME_JSON + json_len(&value.name) + texts
}

/// What the track `found` of `run` says at `at`: nothing past the end of a recording that ended, nor where items are
/// missing.
fn value_of(held: &Held, (run, found): (&PlacedRun, &Found), at: Tick) -> Reply<ValueAtOwned> {
    Ok(match in_effect(held, (run, found), at)? {
        Ok((opened, item)) => ValueAtOwned::Held(opened.held_value((&item, at), found.paced)?),
        Err(Missing::Empty) => ValueAtOwned::Empty,
        Err(Missing::BeforeFirst(first)) => ValueAtOwned::BeforeFirst { first: time(first) },
        Err(Missing::Ended(at)) => ValueAtOwned::Ended { at: time(at) },
        Err(Missing::Gap(from, to)) => ValueAtOwned::Gap { from: time(from), to: to.map(time) },
    })
}

/// Why no item of a track is in effect at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Missing {
    /// It has no items.
    Empty,
    /// Its first item starts then.
    BeforeFirst(Tick),
    /// Its recording ended then.
    Ended(Tick),
    /// Items are missing from then on, until the next one where it came.
    Gap(Tick, Option<Tick>),
}

/// The item of the track `found` of `run` in effect at `at`, with the track opened to tell it.
pub(super) fn in_effect<'a>(
    held: &Held,
    (run, found): (&'a PlacedRun, &'a Found),
    at: Tick,
) -> Reply<Result<(Opened<'a>, PlacedItem), Missing>> {
    let (opened, shift) = opened(held, (run, found))?;
    let item = effect(held, (run, found), (&opened, shift), at)?;
    Ok(item.map(|item| (opened, item)))
}

/// The track `found` of `run` opened, with the ticks from its clock to the session's, to ask [effect] for many times.
pub(super) fn opened<'a>(held: &Held, (run, found): (&'a PlacedRun, &'a Found)) -> Reply<(Opened<'a>, Ticks)> {
    let source = run.source(found).ok_or_else(|| unknown(LookupError::UnknownTrack))?;
    let shift = held.shift(found)?;
    Ok((Opened::open(found, (source, shift), run.written.as_ref())?, shift))
}

/// The item of the track `found` of `run` in effect at `at`, read from that track `opened`, `shift` ticks before the session's.
pub(super) fn effect(
    held: &Held,
    (run, found): (&PlacedRun, &Found),
    (opened, shift): (&Opened<'_>, Ticks),
    at: Tick,
) -> Reply<Result<PlacedItem, Missing>> {
    let Some(item) = opened.reader.last_at(at).map_err(|e| unread(&e))? else {
        return Ok(Err(opened.before_first()?));
    };
    if let Some(end) = opened.ended(run, found).filter(|end| at > *end) {
        return Ok(Err(Missing::Ended(end)));
    }
    let missing = opened.reader.missing_after(&item).filter(|missing| at > missing.start);
    let missing = missing.map(|missing| (missing.start, Some(missing.end)));
    if let Some((from, to)) = missing.or_else(|| lost(held, (found, shift), (item.start, at))) {
        return Ok(Err(Missing::Gap(from, to)));
    }
    Ok(Ok(item))
}

/// The gap the recorder marked on the track `found` in which `at` lies, after its item of `start`; its clock is `shift`
/// ticks before the session's.
fn lost(held: &Held, (found, shift): (&Found, Ticks), (start, at): (Tick, Tick)) -> Option<(Tick, Option<Tick>)> {
    let own = |at: Tick| Tick(at.0.saturating_sub(shift.0));
    let on_session = |at: Tick| Tick(at.0.saturating_add(shift.0));
    let (from, to) = held.gap(found.info.track, own(start), own(at))?;
    Some((on_session(from), to.map(on_session)))
}

impl Opened<'_> {
    /// When its recording ended; `None` while it is written, and for the events of a run on no tape: nobody says how long the
    /// last of them holds.
    pub(super) fn ended(&self, run: &PlacedRun, found: &Found) -> Option<Tick> {
        let has_end = run.written.is_some() || self.reader.period().is_some();
        (has_end && !found.info.open).then_some(self.written.end)
    }

    /// Why nothing is in effect before its first item, or without one.
    fn before_first(&self) -> Reply<Missing> {
        let first = self.reader.items(&ALL_TIME).map_err(|e| unread(&e))?.next();
        let first = first.transpose().map_err(|e| unread(&e))?;
        Ok(first.map_or(Missing::Empty, |first| Missing::BeforeFirst(first.start)))
    }

    /// `item` as the value in effect at a time; on a track that `is_paced`, with when the next one is due. The value of a bank is
    /// that of every signal then: its last change says one alone.
    fn held_value(&self, (item, at): (&PlacedItem, Tick), is_paced: bool) -> Reply<HeldValueOwned> {
        let value = self.decoder.decode(item);
        let due = if is_paced {
            self.reader.due(item).map_err(|e| unread(&e))?
        } else {
            None
        };
        // no number as JSON holds an infinity, and none that says nothing
        let number = value.whole_number().filter(|number| number.number.is_finite());
        let uncertainty = number.as_ref().map(|number| self.uncertainty(item, number)).transpose()?.flatten();
        let with_uncertainty = number.as_ref().zip(uncertainty.as_ref());
        let line = match self.held_signals(at).map_err(|e| unread(&e))? {
            Some(signals) => signals.line,
            None => with_uncertainty.map_or_else(|| value.line(), |(number, uncertainty)| sure::line(number, uncertainty)),
        };
        let place = ItemPlace {
            track: self.info.track,
            at: time(item.start),
            nth: Index::new(item.nth),
        };
        Ok(HeldValueOwned {
            item: place,
            lasting: item.lasting,
            since: place.at,
            end: (self.info.kind == TrackKind::Spans).then(|| time(item.end)),
            line: MaxLen::new(clipped(&line, ITEM_LINE_MAX)).expect("clipped to ITEM_LINE_MAX"),
            number: number.map(|number| number_view(&number, uncertainty)),
            due: due.map(time),
        })
    }
}

fn number_view(number: &ItemNumber<'_>, uncertainty: Option<Uncertainty>) -> ValueNumberOwned {
    ValueNumberOwned { number: number.number, unit: name(&number.unit), uncertainty }
}
