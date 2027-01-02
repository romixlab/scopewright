//! A part of a track, copied for a program that is given no more of it.

use std::error::Error;
use std::sync::Arc;
use sw_api_types::{RunId, TrackRef};
use sw_capture::eventfull_store::{CloseAs, MemoryBound, RunOptions, Store, StoreOptions, StoreWriter};
use sw_capture::{ClockPlace, Tick, TickSpan};
use sw_reader::{TrackReader, TrackSource};
use sw_session::{CopyWriter, TrackCopy};
use ww_si::Bytes;
use ww_tape::ClockNum;

/// Most bytes the copy of a part takes in memory: the program gets a longer one as the whole track, from the project.
const PART_BYTES_MAX: Bytes<u64> = Bytes::new(1 << 30);
/// Most items of a track that came late, which the reader sorts in memory.
const LATE_MAX: usize = 1 << 20;

/// Why a part was not copied.
type PartError = Box<dyn Error + Send + Sync>;

/// A copy, in memory, of the items of track `input` of `store` that start in `span`: the store with it and its
/// run. Times and clock are those of the track. `None` once `stopped`.
///
/// # Errors
///
/// The track does not read, its kind is not copied, or the part is larger than [PART_BYTES_MAX].
pub(crate) fn copied(
    store: &Arc<Store>,
    input: TrackRef,
    (span, stopped): (TickSpan, &dyn Fn() -> bool),
) -> Result<Option<(Arc<Store>, RunId)>, PartError> {
    let copy = copy_of(store, input)?;
    let (memory, mut writer, clock) = begun(store, input)?;
    let run = writer.id();
    let mut items = CopyWriter::on(&mut writer, clock, &copy)?;
    let gaps = copy.gaps().iter().filter_map(|(from, to)| within(span, (*from, *to))).collect();
    if !read(&mut items, (store, input), gaps, (span, stopped))? {
        return Ok(None);
    }
    items.finish()?;
    writer.close(CloseAs::Closed)?;
    Ok(Some((Arc::new(memory), run)))
}

/// What a copy of track `input` of `store` needs to know of it.
fn copy_of(store: &Arc<Store>, input: TrackRef) -> Result<TrackCopy, PartError> {
    let copy = TrackCopy::of(store, input.run, input.track)?.ok_or("the track is not there")?;
    if copy.is_copied() {
        Ok(copy)
    } else {
        Err("a part of a track of this kind cannot be given: start it on the whole track".into())
    }
}

/// A run in memory on the clock of track `input` of `store`: its store, what writes it, and the clock there.
fn begun(store: &Store, input: TrackRef) -> Result<(Store, StoreWriter, ClockNum), PartError> {
    let described = store.described(input.run)?;
    let def = described.track_by_id(input.track).ok_or("the track is not there")?;
    let clock = described.clocks.get(&def.clock.get()).ok_or("the track has no clock")?;
    let memory = Store::memory(StoreOptions::deterministic(), MemoryBound::keeping(PART_BYTES_MAX.get(), PART_BYTES_MAX.get()))?;
    let mut writer = memory.begin_run(&sw_capture::run_record(), RunOptions::deterministic())?;
    let number = ClockNum::new(writer.add_clock(clock)?);
    Ok((memory, writer, number))
}

/// Writes into `items` what track `input` of `store` holds in `span`, and `gaps` between: `false` once `stopped`.
fn read(
    items: &mut CopyWriter,
    (store, input): (&Store, TrackRef),
    gaps: Vec<(Tick, Tick)>,
    on: (TickSpan, &dyn Fn() -> bool),
) -> Result<bool, PartError> {
    let source = TrackSource::Stored { run: input.run, held: Box::new(store.read_relations(input.run)?) };
    let reader = TrackReader::open(&source, input.track, ClockPlace::SESSION, LATE_MAX)?.ok_or("the track has no items to read")?;
    if let Some(bank) = items.bank() {
        let (span, stopped) = on;
        return Ok(reader.copy_signals(bank, &(span.start()..span.end()), (ClockPlace::SESSION, &|| !stopped()))?);
    }
    fill(items, &reader, gaps, on)
}

/// [read] of the items `reader` has, of a track that is no bank.
fn fill(
    items: &mut CopyWriter,
    reader: &TrackReader<'_>,
    gaps: Vec<(Tick, Tick)>,
    (span, stopped): (TickSpan, &dyn Fn() -> bool),
) -> Result<bool, PartError> {
    let mut gaps = gaps.into_iter().peekable();
    // a program takes streams alone, so no state from before the part is missing
    for item in reader.items(&(span.start()..span.end()))? {
        if stopped() {
            return Ok(false);
        }
        let item = item?;
        while let Some((from, to)) = gaps.next_if(|(from, _)| *from <= item.start) {
            items.gap(from, Some(to))?;
        }
        items.push((item.start, item.end), item.flags, &item.payload, item.scale)?;
    }
    gaps.try_for_each(|(from, to)| items.gap(from, Some(to)))?;
    Ok(true)
}

/// The part of the gap from `from` until `to`, or until the end, that lies in `span`.
fn within(span: TickSpan, (from, to): (Tick, Option<Tick>)) -> Option<(Tick, Tick)> {
    let from = from.max(span.start());
    let to = to.map_or(span.end(), |to| to.min(span.end()));
    (from < to).then_some((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_is_cut_to_the_part() {
        let span = TickSpan::new(Tick(10), Tick(20)).expect("it ends after its start");
        assert_eq!(within(span, (Tick(0), Some(Tick(12)))), Some((Tick(10), Tick(12))));
        assert_eq!(within(span, (Tick(15), None)), Some((Tick(15), Tick(20))));
        assert_eq!(within(span, (Tick(20), None)), None, "it begins where the part ends");
    }
}
