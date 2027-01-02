//! What a capture of a logic analyzer says of its lane (LA-4): the names of its channels, a row each, and where it
//! triggered. Read from the marks beside its samples; the samples themselves are not read here.

use std::sync::Arc;
use sw_api_types::eventfull_core::ItemsOwned;
use sw_capture::eventfull_store::Store;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{ClockKey, ClockPlace, RunId, Tick, TickSpan};
use sw_items::logic::{LOGIC_MARK_PATH, LogicMarkOwned, LogicTakeOwned, LogicWayOwned, LogicWhatOwned};
use sw_reader::{ALL_TIME, ReadError, TrackReader, TrackSource};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_si::Index;
use ww_si::units::Channel;
use ww_tape::TrackDefOwned;

/// Most marks read of one capture: it has two.
const MARKS_MAX: usize = 16;

/// A row of a capture's lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicRow {
    /// The number of its channel on the device.
    pub channel: Index<Channel, u8>,
    /// What the capture calls the channel; empty when it has no name.
    pub name: String,
}

/// A capture, as its marks tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicShot {
    /// The clock its ticks are of; [Placement::place](sw_session_clock::Placement::place) places them in the session.
    pub clock: ClockKey,
    /// The time its samples cover.
    pub span: TickSpan,
    /// The rows of its lane, in order.
    pub rows: Vec<LogicRow>,
    /// The sample it triggered on; `None` for a capture that waited for nothing, or never got it.
    pub triggered: Option<Tick>,
    /// What it waited for, in words; empty for a stream.
    pub trigger: String,
}

/// The capture that `run` of `store` is; `None` for any other run.
///
/// # Errors
///
/// [ReadError] when the store cannot read it, as while the run is written.
pub fn logic_shot(store: &Arc<Store>, run: RunId) -> Result<Option<LogicShot>, ReadError> {
    let described = store.described(run)?;
    let Some(def) = described.tracks.values().find(|def| is_marks(def)) else {
        return Ok(None);
    };
    let Some(clock) = described.clocks.get(&def.clock.get()) else {
        return Ok(None);
    };
    let clock = store.clock_names().name(run, clock.key());
    let source = TrackSource::Stored { run, held: Box::new(store.read_relations(run)?) };
    let Some(reader) = TrackReader::open(&source, track_def_id(def), ClockPlace::SESSION, MARKS_MAX)? else {
        return Ok(None);
    };
    let (mut taken, mut triggered) = (None, None);
    for item in reader.items(&ALL_TIME)?.take(MARKS_MAX) {
        let item = item?;
        // a mark that does not read names nothing: the lane shows the numbers of its rows
        let Ok(mark) = LogicMarkOwned::from_ww_bytes_owned(&item.payload) else {
            continue;
        };
        match mark.what {
            LogicWhatOwned::Taken(take) => taken = TickSpan::new(item.start, item.end).map(|span| (span, take)),
            LogicWhatOwned::Triggered => triggered = Some(item.start),
            // a mark of a newer version says nothing this one knows
            LogicWhatOwned::Unknown(_) => {}
        }
    }
    Ok(taken.map(|(span, take)| shot((clock, span), take, triggered)))
}

/// Whether `def` is the track of the marks of a capture.
fn is_marks(def: &TrackDefOwned) -> bool {
    matches!(&def.items, ItemsOwned::ShrinkWrap(ty) if ty.krate.crate_id == sw_items::ITEMS_CRATE && ty.path == LOGIC_MARK_PATH)
}

fn shot((clock, span): (ClockKey, TickSpan), take: LogicTakeOwned, triggered: Option<Tick>) -> LogicShot {
    let rows = take
        .lines
        .into_inner()
        .into_iter()
        .map(|line| LogicRow { channel: line.channel, name: line.name.into_inner() });
    let trigger = match take.way {
        LogicWayOwned::Capture { trigger, .. } => trigger.into_inner(),
        // a way of a newer version names no trigger this one could tell
        LogicWayOwned::Stream | LogicWayOwned::Unknown(_) => String::new(),
    };
    LogicShot { clock, span, rows: rows.collect(), triggered, trigger }
}
