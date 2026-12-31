//! Scene 5's writer: a CAN bus's frames recorded live, 8 filter lanes of 16 identifiers each following them, in which
//! the word appears; then the filter lanes fold into one heat map of frames per identifier, the word at 4 times their
//! height (PLAT-61). The filters and the heat map are the app's own producers, run over the scene's store.

use super::{NONCE, RECORD, Writer};
use crate::DemoError;
use crate::ahead::Ahead;
use crate::can::{self, COLUMN, COLUMNS, Frame, ID_FIRST, IDS_A_ROW, RECORDING, ROWS};
use eventfull_filter::FilterOwned;
use eventfull_histogram::TILE_BINS_DEFAULT;
use std::sync::Arc;
use sw_can::{BUS_DIMENSION, carrying_frames, frame_track};
use sw_capture::eventfull_store::{EventsWriter, RunOptions, Store, StoreError};
use sw_capture::{Capture, CaptureError, Captures, RunId, Tick, TickSpan, TrackHints, TrackId};
use sw_producers::filter::{Filter, FilterSettings};
use sw_producers::heat_map::{HeatMap, HeatMapSettings};
use sw_session_clock::SessionClock;
use ww_si::units::Event;
use ww_si::{Count, Magnitude, Micros, Nanos};
use ww_snapshots::Resolver;

/// The frames lane's title: the frame track's label.
pub const CAN_LABEL: &str = sw_can::FRAME_LABEL;

/// The filter lanes under the frames, each the frames of 16 identifiers: 4 rows of the word.
pub const FILTERS: usize = 8;

/// When the filter lanes fold into the heat map, into the scene: the frames recorded, then held 2 s.
const FOLD: Micros<u32> = Micros::new(RECORDING.get() + 2_000_000);

/// The bus the frame track names: its bit rate, which the lane's title shows.
const BUS: &str = "500 kbit/s";

/// The heat map's lane title.
pub const HEAT_MAP_LABEL: &str = "Frames per ID";

/// The field of a frame both the filters and the heat map read: a standard frame's identifier.
const ID_FIELD: &str = "frame.id.Standard";

/// Identifiers of a filter lane: the rows of the word it holds, 4 of the heat map's.
const IDS_A_FILTER: u16 = ROWS / FILTERS as u16 * IDS_A_ROW;

/// What tells the heat map's run from the frames' and the filters'.
const HEAT_MAP_NONCE: u64 = NONCE + 1 + FILTERS as u64;

const _: () = assert!(ROWS % FILTERS as u16 == 0, "each filter lane holds whole rows of the word");

/// Scene 5 in a store of its own: the frames' run and track, the filters following it, then the heat map.
pub(crate) struct Can {
    /// The filters still open, top to bottom; dropped before the store.
    filters: Vec<Filter>,
    /// The frames' run and its bus, open until the scene ends so the timeline shows it as it was written; dropped
    /// before the store.
    writing: (Capture, Bus),
    pub(crate) captures: Captures,
    /// The frames' run.
    run: RunId,
    /// The frames' track.
    pub(crate) track: TrackId,
    /// The filter lanes' runs and tracks, top to bottom.
    pub(crate) filtered: Vec<(RunId, TrackId)>,
    /// The heat map in the making, from the last frame on until the filter lanes fold into it.
    counting: Option<Ahead<Counted>>,
    /// The heat map's track, once the filter lanes folded into it.
    pub(crate) heat_map: Option<TrackId>,
    /// What finds the API snapshots the frames' bundle leaves out, which the heat map reads their identifiers with.
    snapshots: Option<&'static Resolver>,
}

/// A heat map counted whole and kept off the timeline: its run and its track.
type Counted = (RunId, TrackId);

impl Can {
    /// Scene 5 in a store of its own, the frames' track added and the filters begun over it, nothing written yet;
    /// `snapshots` finds the API snapshots a frame's identifier needs.
    pub(crate) fn begin(snapshots: Option<&'static Resolver>) -> Result<Self, DemoError> {
        let captures = carrying_frames(Captures::in_memory(SessionClock::new(RECORD, Tick(0)))?);
        let mut capture = captures.begin(NONCE)?;
        let (track, bus) = Bus::add(&mut capture)?;
        let run = capture.id();
        let filters = (0..FILTERS)
            .map(|lane| begin_filter(&captures, (run, track), (lane, snapshots)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            filtered: filters.iter().map(|filter| (filter.run(), filter.track())).collect(),
            filters,
            writing: (capture, bus),
            captures,
            run,
            track,
            counting: None,
            heat_map: None,
            snapshots,
        })
    }

    /// Writes the frames that end by `into` the scene, the filters following them; the heat map in their place once
    /// it is time to fold.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), DemoError> {
        let wrote = self.writing.1.write(Tick(i64::from(into.get()) * 1_000))?;
        self.follow(wrote)?;
        if into >= FOLD
            && let Some(counting) = self.counting.take()
        {
            self.fold(counting.take()?)?;
        }
        Ok(())
    }

    /// Steps the filters over the frames written, when `wrote`; the last frame written, counts the heat map on a thread
    /// of its own, long before the fold. From then on each call closes one filter: a close, and the timeline reading the
    /// closed run anew, takes a good part of a frame, so all of them in one frame would stop the view.
    fn follow(&mut self, wrote: bool) -> Result<(), DemoError> {
        if wrote {
            for filter in &mut self.filters {
                filter.step()?;
            }
            if !self.writing.1.recording() {
                let (store, frames, snapshots) = (Arc::clone(self.captures.store()), (self.run, self.track), self.snapshots);
                self.counting = Some(Ahead::start(move || count(&store, frames, snapshots))?);
            }
        } else if !self.writing.1.recording()
            && let Some(filter) = self.filters.pop()
        {
            filter.finish()?;
        }
        Ok(())
    }

    /// Takes the filter lanes off the timeline and shows the heat map in their place. A run still written shows itself,
    /// so a filter still open closes first: none is, unless the loop took fewer steps than there are filters.
    fn fold(&mut self, (counted, track): Counted) -> Result<(), DemoError> {
        for filter in self.filters.drain(..) {
            filter.finish()?;
        }
        for &(run, _) in &self.filtered {
            self.captures.unshow(run)?;
        }
        self.captures.show(counted)?;
        self.heat_map = Some(track);
        Ok(())
    }

    /// Whether the frames still record.
    pub(crate) fn recording(&self) -> bool {
        self.writing.1.recording()
    }

    /// The span the view fits once the frames are recorded: every column of the word.
    pub(crate) fn span() -> TickSpan {
        TickSpan::new(Tick(0), Tick(i64::from(COLUMNS) * COLUMN.get())).expect("the frames last")
    }
}

/// Counts the frames of track `track` of run `run` in `store` per identifier and column of the word into the heat map.
fn count(store: &Arc<Store>, (run, track): (RunId, TrackId), snapshots: Option<&'static Resolver>) -> Result<Counted, DemoError> {
    let settings = heat_map_settings();
    let options = RunOptions {
        nonce: HEAT_MAP_NONCE,
        kept_back: true,
        ..RunOptions::deterministic()
    };
    let resolve = |version: &_| snapshots.and_then(|resolver| resolver.snapshot(version));
    let mut heat_map = HeatMap::begin(store, (run, track), (&settings, options), (None, &resolve))?;
    heat_map.step()?;
    let counted = (heat_map.run(), heat_map.track());
    heat_map.finish()?;
    Ok(counted)
}

/// The frames' track being written, from its tick 0.
pub(crate) struct Bus {
    writer: EventsWriter,
    /// Every frame the scene records, by start.
    frames: Vec<Frame>,
    /// Frames written so far.
    written: Count<Event, u64>,
}

impl Writer for Bus {
    type Tracks = TrackId;

    /// Adds the frames' track to `capture`, whose store carries the frames' bundle ([carrying_frames]), nothing
    /// written yet.
    fn add(capture: &mut Capture) -> Result<(TrackId, Self), CaptureError> {
        let (track, writer) = capture.add_events(&frame_track(&[(BUS_DIMENSION, BUS)]), TrackHints::default())?;
        Ok((track, Self { writer, frames: can::frames(), written: Count::new(0) }))
    }

    fn whole(mut self) -> Result<(), StoreError> {
        self.write(Tick(i64::from(RECORDING.get()) * 1_000)).map(drop)
    }
}

impl Bus {
    /// Writes and seals the frames that end by `now`; whether there were any.
    pub(crate) fn write(&mut self, now: Tick) -> Result<bool, StoreError> {
        let from = usize::try_from(self.written.get()).expect("frames held in memory");
        let rest = &self.frames[from..];
        let due = rest.partition_point(|frame| frame.end <= now);
        if due == 0 {
            return Ok(false);
        }
        for frame in &rest[..due] {
            self.writer.push(frame.start, frame.end, 0, &frame.item)?;
        }
        self.writer.seal()?;
        self.written = Count::new(self.written.get() + u64::try_from(due).expect("frames held in memory"));
        Ok(true)
    }

    /// Whether frames are left to write.
    pub(crate) fn recording(&self) -> bool {
        self.written.get() < self.frames.len() as u64
    }
}

/// The lowest identifier of filter lane `lane`, the top lane 0: the top lane holds the lowest, as the word's top row
/// does, so the word stands upright across the lanes in their order.
fn lowest_of(lane: usize) -> u16 {
    ID_FIRST + u16::try_from(lane).expect("below FILTERS") * IDS_A_FILTER
}

/// The settings of filter lane `lane`, the top lane 0: the frames of its 16 identifiers, titled by them.
pub(crate) fn filter_settings(lane: usize) -> FilterSettings {
    let lowest = lowest_of(lane);
    let highest = lowest + IDS_A_FILTER - 1;
    FilterSettings {
        // The identifiers are whole numbers: half a step either side keeps both ends.
        filter: FilterOwned {
            field: ID_FIELD.to_owned(),
            above: Some(f64::from(lowest) - 0.5),
            below: Some(f64::from(highest) + 0.5),
        },
        span: None,
        instance: u32::try_from(lane).expect("below FILTERS"),
        label: Some(format!("IDs 0x{lowest:03X}-0x{highest:03X}")),
    }
}

/// The settings of the heat map: the frames per identifier, a row of the word a bin, per column of the word.
pub(crate) fn heat_map_settings() -> HeatMapSettings {
    HeatMapSettings {
        window: Nanos::new(COLUMN.get().unsigned_abs()),
        step: Nanos::new(COLUMN.get().unsigned_abs()),
        field: ID_FIELD.to_owned(),
        origin: i64::from(ID_FIRST),
        width: u64::from(IDS_A_ROW),
        bins: u32::from(ROWS),
        scale: Magnitude::ONE,
        tile_bins: TILE_BINS_DEFAULT,
        span: None,
        instance: 0,
        label: Some(HEAT_MAP_LABEL.to_owned()),
        // the lowest identifiers on top, as the word's top row and the top filter lane hold them
        low_end_on_top: true,
    }
}

/// Begins filter lane `lane` over the frames' track `track` of run `run` in `captures`: the frames of its 16
/// identifiers, on a run of its own, titled by them; `snapshots` finds the API snapshots a frame's identifier needs.
fn begin_filter(
    captures: &Captures,
    (run, track): (RunId, TrackId),
    (lane, snapshots): (usize, Option<&'static Resolver>),
) -> Result<Filter, DemoError> {
    let settings = filter_settings(lane);
    let nonce = NONCE + 1 + u64::try_from(lane).expect("below FILTERS");
    let options = RunOptions { nonce, ..RunOptions::deterministic() };
    let resolve = |version: &_| snapshots.and_then(|resolver| resolver.snapshot(version));
    Ok(Filter::begin(captures.store(), (run, track), (&settings, options), (None, &resolve))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_filter_lane_holds_the_lowest_identifiers() {
        assert_eq!((lowest_of(0), lowest_of(FILTERS - 1)), (0x100, 0x170));
        assert_eq!(IDS_A_FILTER, 16);
    }
}
