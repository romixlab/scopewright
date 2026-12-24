//! The items of a clip written on its run, track by track.

use super::{Items, Reply, Source, go_on, internal};
use crate::read::{Opened, unread};
use crate::record::too_many;
use core::iter::Peekable;
use core::ops::Range;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use sw_capture::eventfull_store::StoreError;
use sw_capture::{Capture, CopyWriter, Tick};
use sw_capture_api::CaptureError;
use sw_reader::{ALL_TIME, PlacedItem};
use wire_weaver::call::CallError;
use ww_si::Magnitude;

/// Most different items that start at one time on a track copied from several runs.
const SAME_MAX: usize = 1 << 20;

/// Writes one track of the clip from `sources`, in order of start. An item another run holds just as well, as a clip
/// saved before does, is written once. Gives where the latest of its items ends, on the session's clock.
pub(super) fn write(capture: &mut Capture, sources: &[Source], range: &Range<Tick>, gone: &AtomicBool) -> Reply<Tick> {
    let mut latest = range.start;
    let Some(first) = sources.first() else { return Ok(latest) };
    let mut writer = capture.add_copy(&first.taken.copy).map_err(|error| not_written(&error))?;
    // where one run lost its source another may have recorded, so only a track of one run keeps its gaps
    let mut gaps = if sources.len() == 1 {
        Gaps::of(first, range)
    } else {
        Gaps::default()
    };
    let opened = sources.iter().map(|source| Opened::new(&source.taken.placed)).collect::<Reply<Vec<_>>>()?;
    let heads = sources.iter().zip(&opened).map(|(source, opened)| source.items(opened, range));
    let mut heads = heads.collect::<Reply<Vec<_>>>()?;
    let mut same = Same::default();
    while let Some((run, item)) = earliest(&mut heads) {
        go_on(gone)?;
        let item = item.map_err(|error| unread(&error))?;
        if heads.len() > 1 && same.is_from_another(run, &item)? {
            continue;
        }
        gaps.write(&mut writer, item.start, range.start)?;
        let (start, end) = (on_clip(item.start, range.start), on_clip(item.end, range.start));
        let written = writer.push((start, end), item.flags, &item.payload, item.scale);
        written.map_err(|error| not_written(&error))?;
        latest = latest.max(item.end);
    }
    gaps.write(&mut writer, range.end, range.start)?;
    writer.finish().map_err(|error| not_written(&error))?;
    Ok(latest)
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
#[derive(Default)]
struct Same {
    start: Option<Tick>,
    /// The first run that gave each: by its end, flags, scale and payload.
    first: HashMap<(Tick, u32, Option<Magnitude>, Vec<u8>), usize>,
}

impl Same {
    /// Whether a run other than `run` gave `item` before. What one run holds twice is two items.
    ///
    /// # Errors
    ///
    /// [LimitError::TooMany](sw_api_types::LimitError::TooMany) past [SAME_MAX] items at one start.
    fn is_from_another(&mut self, run: usize, item: &PlacedItem) -> Reply<bool> {
        if self.start != Some(item.start) {
            self.start = Some(item.start);
            self.first.clear();
        }
        let key = (item.end, item.flags, item.scale, item.payload.clone());
        if let Some(first) = self.first.get(&key) {
            return Ok(*first != run);
        }
        if self.first.len() >= SAME_MAX {
            return Err(CallError::Api(too_many(SAME_MAX)));
        }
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
        let mut same = Same::default();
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
}
