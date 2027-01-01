//! The items of a clip written on its run, track by track.

use crate::clip::{Items, Source, go_on, internal};
use crate::room::Room;
use core::iter::Peekable;
use core::ops::Range;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use sw_capture::eventfull_store::StoreError;
use sw_capture::{Capture, Tick, Ticks};
use sw_capture_api::CaptureError;
use sw_reader::{ALL_TIME, PlacedItem};
use sw_session::CopyWriter;
use sw_settings::Bytes;
use sw_track_reads::{Opened, Reply, too_many, unread};
use wire_weaver::call::CallError;
use ww_si::Magnitude;

/// Most different items that start at one time on a track copied from several runs.
const SAME_MAX: usize = 1 << 20;
/// Most bytes they take in memory.
const SAME_BYTES_MAX: Bytes = Bytes::new(256 << 20);

/// Writes one track of the clip from `sources`, in order of start. An item another run holds just as well, as a clip
/// saved before does, is written once. Gives where the latest of its items ends, on the session's clock.
pub(super) fn write(capture: &mut Capture, sources: &[Source], range: &Range<Tick>, gone: &AtomicBool) -> Reply<Tick> {
    let Some(first) = sources.first() else { return Ok(range.start) };
    // where one run lost its source another may have recorded, so only a track of one run keeps its gaps
    let gaps = if sources.len() == 1 {
        Gaps::of(first, range)
    } else {
        Gaps::default()
    };
    let mut writer = CopyWriter::new(capture, &first.taken.copy).map_err(|error| not_written(&error))?;
    if writer.bank().is_some() {
        return write_bank(writer, sources, range, gone);
    }
    let mut lane = Lane { writer, gaps, start: range.start, latest: range.start };
    let opened = sources.iter().map(|source| Opened::new(&source.taken.placed)).collect::<Reply<Vec<_>>>()?;
    let mut merged = Merged::of(sources, &opened, range)?;
    while let Some(item) = merged.take_next(gone)? {
        lane.push(&item)?;
    }
    lane.finish(range.end)
}

/// [write] of a bank of signals: what its signals are in the range, from each run in order of time. Where two runs hold the
/// same stretch the one that began first counts.
fn write_bank(mut writer: CopyWriter, sources: &[Source], range: &Range<Tick>, gone: &AtomicBool) -> Reply<Tick> {
    let opened = sources.iter().map(|source| Opened::new(&source.taken.placed)).collect::<Reply<Vec<_>>>()?;
    let mut latest = range.start;
    let mut runs: Vec<_> = opened.iter().map(|opened| &opened.reader).collect();
    runs.sort_by_cached_key(|run| run.signals_from());
    for run in runs {
        let Some(bank) = writer.bank() else { break };
        let to_clip = Ticks(on_clip(Tick(0), range.start).0);
        let is_whole = run.copy_signals(bank, range, (to_clip, &|| go_on(gone).is_ok()));
        if !is_whole.map_err(|error| not_written(&error.into()))? {
            go_on(gone)?;
        }
        latest = latest.max(run.signals_known_to().map_or(range.start, |end| end.min(range.end)));
    }
    writer.finish().map_err(|error| not_written(&error))?;
    Ok(latest)
}

/// A track of the clip being written, given its items and gaps on the session's clock.
struct Lane {
    writer: CopyWriter,
    gaps: Gaps,
    /// Where the clip starts.
    start: Tick,
    /// Where the latest item so far ends.
    latest: Tick,
}

impl Lane {
    /// Writes `item`, after the gaps that began by its start.
    fn push(&mut self, item: &PlacedItem) -> Reply<()> {
        self.gaps.write(&mut self.writer, item.start, self.start)?;
        let (start, end) = (on_clip(item.start, self.start), on_clip(item.end, self.start));
        let written = self.writer.push((start, end), item.flags, &item.payload, item.scale);
        written.map_err(|error| not_written(&error))?;
        self.latest = self.latest.max(item.end);
        Ok(())
    }

    /// Writes the gaps left until `end`, where the clip ends, and makes the track final. Gives where the latest of its
    /// items ends.
    fn finish(mut self, end: Tick) -> Reply<Tick> {
        self.gaps.write(&mut self.writer, end, self.start)?;
        self.writer.finish().map_err(|error| not_written(&error))?;
        Ok(self.latest)
    }
}

/// The items of a track from every run it is copied from, in order of start, each once.
struct Merged<'s> {
    heads: Vec<Peekable<Items<'s>>>,
    same: Same,
}

impl<'s> Merged<'s> {
    /// Those of `sources` in `range`, each read through its track in `opened`.
    fn of(sources: &'s [Source], opened: &'s [Opened<'_>], range: &'s Range<Tick>) -> Reply<Self> {
        let heads = sources.iter().zip(opened).map(|(source, opened)| source.items(opened, range));
        Ok(Self {
            heads: heads.collect::<Reply<_>>()?,
            same: Same::within(SAME_BYTES_MAX),
        })
    }

    /// The next item no other run gave before; `None` after the last.
    fn take_next(&mut self, gone: &AtomicBool) -> Reply<Option<PlacedItem>> {
        while let Some((run, item)) = earliest(&mut self.heads) {
            go_on(gone)?;
            let item = item.map_err(|error| unread(&error))?;
            if self.heads.len() > 1 && self.same.is_from_another(run, &item)? {
                continue;
            }
            return Ok(Some(item));
        }
        Ok(None)
    }
}

/// The item of `heads` that starts first, and which of them it came from. An error comes before any item.
fn earliest(heads: &mut [Peekable<Items<'_>>]) -> Option<(usize, Result<PlacedItem, StoreError>)> {
    let starts = heads.iter_mut().enumerate().filter_map(|(nth, head)| {
        let start = head.peek()?.as_ref().map_or(ALL_TIME.start, |item| item.start);
        Some((start, nth))
    });
    let (_, nth) = starts.min()?;
    Some((nth, heads.get_mut(nth)?.next()?))
}

/// The items written at the start the copy reached, to find one that several runs hold.
struct Same {
    start: Option<Tick>,
    /// The first run that gave each: by its end, flags, scale and payload.
    first: HashMap<(Tick, u32, Option<Magnitude>, Vec<u8>), usize>,
    /// What more of them may take in memory.
    room: Room,
}

impl Same {
    /// None yet, which take at most `max` in memory.
    fn within(max: Bytes) -> Self {
        Self { start: None, first: HashMap::new(), room: Room::new(max) }
    }

    /// Whether a run other than `run` gave `item` before. What one run holds twice is two items.
    ///
    /// # Errors
    ///
    /// [LimitError::TooMany](sw_api_types::LimitError::TooMany) past [SAME_MAX] items at one start, an invalid
    /// argument once they take more memory than there is room for.
    fn is_from_another(&mut self, run: usize, item: &PlacedItem) -> Reply<bool> {
        if self.start != Some(item.start) {
            self.start = Some(item.start);
            self.first.clear();
            self.room.clear();
        }
        let key = (item.end, item.flags, item.scale, item.payload.clone());
        if let Some(first) = self.first.get(&key) {
            return Ok(*first != run);
        }
        if self.first.len() >= SAME_MAX {
            return Err(CallError::Api(too_many(SAME_MAX)));
        }
        self.room.take(item)?;
        self.first.insert(key, run);
        Ok(false)
    }
}

/// The session's tick `at` on the clock of a clip that starts at `start`.
pub(super) fn on_clip(at: Tick, start: Tick) -> Tick {
    Tick(at.0.saturating_sub(start.0))
}

/// Where the source of a track was lost, on the session's clock, in order. A gap goes in before the first item after
/// it began.
#[derive(Default)]
struct Gaps {
    left: std::vec::IntoIter<(Tick, Option<Tick>)>,
    next: Option<(Tick, Option<Tick>)>,
}

impl Gaps {
    /// Those of `source` that reach into `range`; one without an end lasts until the source comes back.
    fn of(source: &Source, range: &Range<Tick>) -> Self {
        let on_session = |at: Tick| Tick(at.0.saturating_add(source.taken.placed.shift.0));
        let gaps = source.taken.copy.gaps().iter();
        let gaps = gaps.map(|&(from, to)| (on_session(from), to.map(|to| on_session(to).min(range.end))));
        let reaching = gaps.filter(|(from, to)| *from < range.end && to.is_none_or(|to| to > range.start));
        let mut left = reaching.collect::<Vec<_>>().into_iter();
        let next = left.next();
        Self { left, next }
    }

    /// Writes those that begin by `until`, for a clip that starts at `start`.
    fn write(&mut self, writer: &mut CopyWriter, until: Tick, start: Tick) -> Reply<()> {
        while let Some((from, to)) = self.next.filter(|(from, _)| *from <= until) {
            let written = writer.gap(on_clip(from, start), to.map(|to| on_clip(to, start)));
            written.map_err(|error| not_written(&error))?;
            self.next = self.left.next();
        }
        Ok(())
    }
}

/// The clip could not be written because of `error`.
fn not_written(error: &sw_capture::CaptureError) -> CallError<CaptureError> {
    internal(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant at `start` that holds `payload`.
    fn item(start: i64, payload: &[u8]) -> PlacedItem {
        PlacedItem {
            start: Tick(start),
            end: Tick(start),
            nth: 0,
            lasting: None,
            flags: 0,
            payload: payload.to_vec(),
            scale: None,
        }
    }

    #[test]
    fn an_item_two_runs_hold_is_one_and_an_item_one_run_holds_twice_is_two() {
        let mut same = Same::within(SAME_BYTES_MAX);
        // the items of the first run at a start come before those of the second
        let given = [
            (0, item(1, b"a"), false),
            (0, item(1, b"a"), false),
            (1, item(1, b"a"), true),
            (1, item(1, b"b"), false),
            (1, item(2, b"a"), false),
        ];
        for (nth, (run, item, held)) in given.into_iter().enumerate() {
            let found = same.is_from_another(run, &item).expect("few items");
            assert_eq!(found, held, "item {nth}, of run {run}");
        }
    }

    #[test]
    fn the_items_of_one_start_take_a_bounded_part_of_the_memory() {
        let payload = |nth: u8| [nth; 1 << 10];
        let mut same = Same::within(Bytes::new(4 << 10));
        let mut add = |start: i64, nth: u8| same.is_from_another(0, &item(start, &payload(nth)));
        let held = (0..10).take_while(|nth| add(1, *nth).is_ok()).count();
        assert_eq!(held, 3, "three of 1 KiB and what is beside them fit 4 KiB");
        let refused = add(1, 20).expect_err("full");
        assert!(matches!(refused, CallError::Common(_)), "a typed error: {refused:?}");
        add(2, 20).expect("the next start begins anew");
    }
}
