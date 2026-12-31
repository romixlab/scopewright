//! The run of a program's result: what its record keeps, the empty one a new lane shows, and its tracks.

use eventfull_core::ClockSpan;
use eventfull_feed_store::FEED_DIMENSION;
use eventfull_time::Clock;
use std::error::Error;
use sw_analyses_api::{PROGRAM_TRACKS_MAX, ResultLane};
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::describe::{derived_dimensions, track_def_id};
use sw_capture::eventfull_store::{Aborted, CloseAs, RunOptions, Store, StoreError, StoreWriter};
use sw_capture::{Captures, TickSpan};
use sw_items::script::SCRIPT_ITEM_PATH;
use wire_weaver::shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};
use ww_api::prelude::*;
use ww_tape::{ClockNum, DimensionOwned, Ends, EventsDef, ItemsOwned, TrackDefOwned, TrackKey, TrackKindOwned, TrackNum, TrackRepeat};

use super::PRODUCER;
use crate::record::result_record;

/// The key of the identity of the empty track a new lane shows.
const EMPTY_KEY: u64 = 0x5c21_97a7;
/// The dimension that names what made a track.
const MADE_BY: &str = "producer";

/// What made a result, as its run's record and the project's recipe keep it.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Settings<'i> {
    /// The program's id.
    pub program: &'i str,
    /// The id of its decoder or analysis.
    pub pipeline: &'i str,
    /// The version of the program; empty for a lane nothing is made on yet.
    pub version: &'i str,
    /// Its settings, an object of JSON by group and field.
    pub settings: &'i str,
    /// Which result lane over the input's track it is on.
    pub lane: ResultLane,
    /// The ticks of the input's clock it reads alone.
    pub span: Option<TickSpan>,
}

/// `settings` of a result as one nothing is made on yet has them; `None` for bytes this version cannot read.
pub(crate) fn without_version(settings: &[u8]) -> Option<Vec<u8>> {
    let read = SettingsOwned::from_ww_bytes_owned(settings).ok()?;
    SettingsOwned { version: String::new(), ..read }.to_ww_bytes_owned().ok()
}

type Failed = Box<dyn Error + Send + Sync>;

/// Begins a run of `captures` with `options` for a result over `input`, shown over `range`, made with `settings`.
///
/// # Errors
///
/// When the input is not described, the settings do not fit their bytes, or the store refuses the run.
pub(super) fn begin(
    captures: &Captures,
    (input, range): (TrackRef, Option<ClockSpan>),
    settings: &SettingsOwned,
    options: RunOptions,
) -> Result<StoreWriter, Failed> {
    let store = captures.store();
    let described = store.described(input.run)?;
    let def = described.track_by_id(input.track).ok_or("the input's run does not describe it")?;
    let settings = settings
        .to_ww_bytes_owned()
        .map_err(|error| format!("the settings do not fit their form: {error:?}"))?;
    let record = result_record(PRODUCER, (input.run, def, range), settings).ok_or("the input's dimensions name no track")?;
    Ok(store.begin_run(&record, options)?)
}

/// Writes the empty result that a new lane named `label` shows until its first one is made: its run and its track.
///
/// # Errors
///
/// What [begin] says, or the store refuses the track.
pub(super) fn empty(
    captures: &Captures,
    on: (TrackRef, Option<ClockSpan>),
    (settings, label): (&SettingsOwned, &str),
    options: RunOptions,
) -> Result<TrackRef, Failed> {
    let input = on.0;
    let described = captures.store().described(input.run)?;
    let def = described.track_by_id(input.track).ok_or("the input's run does not describe it")?;
    let clock = described.clocks.get(&def.clock.get()).ok_or("the input's run does not describe its clock")?;
    let mut writer = begin(captures, on, settings, options)?;
    let run = writer.id();
    match write_empty(&mut writer, (def, clock), (settings, label)) {
        Ok(track) => Ok(TrackRef { run, track }),
        Err(error) => {
            // closed first: a run still written is not dropped; the first error is the one to tell
            drop(writer.close(CloseAs::Aborted { why: "the empty result was not written" }));
            drop(writer);
            crate::analysis::discard(captures, run);
            Err(error.into())
        }
    }
}

/// Writes the empty track over `input`, whose clock is `clock`, into the run of `writer` and closes it: the track's id.
fn write_empty(
    writer: &mut StoreWriter,
    (input, clock): (&TrackDefOwned, &Clock),
    said: (&SettingsOwned, &str),
) -> Result<TrackId, StoreError> {
    let clock = writer.add_clock(clock)?;
    let def = empty_track(input, (writer.next_track_number()?, clock), said);
    writer.add_events_track(&def)?.seal()?;
    writer.close(CloseAs::Closed)?;
    Ok(track_def_id(&def))
}

/// The definition of the empty track over `input` as track `number` on `clock` of its run.
fn empty_track(input: &TrackDefOwned, (number, clock): (u32, u32), (settings, label): (&SettingsOwned, &str)) -> TrackDefOwned {
    let mut dimensions = derived_dimensions(input, PRODUCER, settings.lane.0);
    dimensions.push(DimensionOwned { name: "program".to_owned(), value: settings.program.clone() });
    dimensions.push(DimensionOwned { name: "pipeline".to_owned(), value: settings.pipeline.clone() });
    dimensions.sort_by(|a, b| a.name.cmp(&b.name));
    TrackDefOwned {
        number: TrackNum::new(number),
        key: TrackKey(EMPTY_KEY),
        clock: ClockNum::new(clock),
        dimensions,
        items: ItemsOwned::ShrinkWrap(sw_items::type_ref_owned(SCRIPT_ITEM_PATH)),
        label: label.to_owned(),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Events(EventsDef { ends: Ends::Spans, flags: false }),
        owner: [0; 32],
        relations: Vec::new(),
        defined_twice: false,
    }
}

/// The tracks of a program's run `run` of `store`, in the program's order, and how many values and items they hold; `None`
/// for a run that does not read, one of no track, and one of more tracks than a program makes: a file can hold any.
pub(super) fn tracks_of(store: &Store, run: RunId) -> Option<(Vec<TrackRef>, u64)> {
    let described = store.described(run).ok()?;
    let is_ours = |def: &&TrackDefOwned| {
        let made = def.dimensions.iter().any(|d| d.name == MADE_BY && d.value == PRODUCER);
        // the list of numbers the store keeps beside each track is not the program's
        made && def.dimensions.iter().all(|d| d.name != FEED_DIMENSION)
    };
    let ours = described.tracks.values().filter(is_ours);
    let tracks: Vec<TrackRef> = ours.map(|def| TrackRef { run, track: track_def_id(def) }).collect();
    if tracks.is_empty() || tracks.len() > PROGRAM_TRACKS_MAX {
        return None;
    }
    let held = store.read_run(run).ok()?;
    let ends = tracks.iter().map(|track| held.chain_of(track.track).sealed_end(track.track));
    let items = ends.map(|end| end.map_or(0, |end| end.items)).sum();
    Some((tracks, items))
}

/// Shows `tracks`, of one run of `store`, over `ranges`, a `None` one all of the timeline.
///
/// # Errors
///
/// [StoreError] when the store refuses a put.
pub(super) fn show(store: &Store, tracks: &[TrackRef], ranges: &[Option<ClockSpan>]) -> Result<(), StoreError> {
    let Some(first) = tracks.first() else { return Ok(()) };
    let ids: Vec<TrackId> = tracks.iter().map(|track| track.track).collect();
    for range in ranges {
        // the run holds its puts: dropping it takes them back
        let _put = store.put(first.run, &ids, *range, Aborted::Refuse)?;
    }
    Ok(())
}
