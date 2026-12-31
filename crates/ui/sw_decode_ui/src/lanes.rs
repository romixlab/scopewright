//! The digital lanes of the project whose channels a decoder of lines can read, each channel with its number on the device
//! and its name, where the capture kept them.

use std::collections::BTreeMap;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::SourceInfoOwned;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{EventReads, StoreError};
use sw_capture::{Captures, DEVICE_DIMENSION, RunId, TrackId};
use sw_decode::DecodeError;
use sw_items::logic::{ANALYZER_DIMENSION, LOGIC_MARK_LABEL, LogicMarkOwned, LogicTakeOwned, LogicWhatOwned};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::units::{Channel, Item};
use ww_si::{Count, Index};
use ww_tape::samples::Scalar;
use ww_tape::{ItemsOwned, TrackDefOwned, TrackKindOwned};

/// Most marks of a run looked at for the names of its channels, the newest first.
const MARKS_MAX: Count<Item, u64> = Count::new(64);

/// A digital lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lane {
    pub(crate) source: SourceRefOwned,
    /// Its channels, in the order the lane has them.
    pub(crate) channels: Vec<Named>,
}

/// A channel of a lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    /// Its number on the device, or its place in the lane where the capture kept none.
    pub(crate) number: Index<Channel, u16>,
    /// Its name; empty for one without.
    pub(crate) name: String,
}

/// The digital lanes among `sources`, in their order, each as its newest recording has it.
///
/// # Errors
///
/// [DecodeError::Store] when the store of `captures` does not read.
pub(crate) fn read(captures: &Captures, sources: &[SourceInfoOwned]) -> Result<Vec<Lane>, DecodeError> {
    let mut found = Vec::new();
    for (track, run) in newest(captures)? {
        let described = captures.store().described(run)?;
        let Some(def) = described.track_by_id(track) else { continue };
        let Some(channels) = channels_of(def) else { continue };
        let Some(of) = sw_decode::source_of_track(captures, run, track)? else {
            continue;
        };
        let is_it = |info: &SourceInfoOwned| info.source.role.0.as_str() == of.role && info.source.path.as_str() == of.path;
        let Some((at, info)) = sources.iter().enumerate().find(|(_, info)| is_it(info)) else {
            continue;
        };
        let marks = described.tracks.values().find(|marks| tells_of(marks, def)).map(track_def_id);
        let take = marks.map(|marks| take_of(captures, (run, marks))).transpose()?.flatten();
        let lane = Lane {
            source: info.source.clone(),
            channels: named(channels, take.as_ref()),
        };
        found.push((at, lane));
    }
    found.sort_by_key(|(at, _)| *at);
    found.dedup_by_key(|(at, _)| *at);
    Ok(found.into_iter().map(|(_, lane)| lane).collect())
}

/// Each track of the project with the run that has it: the one still written, else the newest shown.
fn newest(captures: &Captures) -> Result<BTreeMap<TrackId, RunId>, StoreError> {
    let shown = captures.store().snapshot()?;
    let mut newest: BTreeMap<_, _> = shown.layers.iter().filter_map(|(track, layers)| Some((*track, layers.last()?.run))).collect();
    for run in shown.runs.keys() {
        for def in captures.store().described(*run)?.tracks.values() {
            newest.insert(track_def_id(def), *run);
        }
    }
    Ok(newest)
}

/// How many channels `def` has; `None` for a track that holds no levels.
fn channels_of(def: &TrackDefOwned) -> Option<Count<Channel, u16>> {
    let holds_levels = matches!(&def.items, ItemsOwned::Numbers { element, .. } if element.scalar() == Scalar::Bool);
    match &def.kind {
        TrackKindOwned::Series(series) if holds_levels => Some(Count::new(u16::try_from(series.channels.0).unwrap_or(u16::MAX))),
        _ => None,
    }
}

fn dimension<'a>(def: &'a TrackDefOwned, name: &str) -> Option<&'a str> {
    def.dimensions
        .iter()
        .find(|dimension| dimension.name == name)
        .map(|dimension| dimension.value.as_str())
}

/// Whether `marks` is the track of marks of the analyzer whose lane is `lane`, called `logic:0-3` after it.
fn tells_of(marks: &TrackDefOwned, lane: &TrackDefOwned) -> bool {
    let is_of = |analyzer: &str| lane.label.strip_prefix(analyzer).is_some_and(|rest| rest.starts_with(':'));
    marks.label == LOGIC_MARK_LABEL
        && dimension(marks, DEVICE_DIMENSION) == dimension(lane, DEVICE_DIMENSION)
        && dimension(marks, ANALYZER_DIMENSION).is_some_and(is_of)
}

/// What the newest capture on the track `marks` of `run` was set to; `None` while none is told.
fn take_of(captures: &Captures, (run, marks): (RunId, TrackId)) -> Result<Option<LogicTakeOwned>, StoreError> {
    let store = captures.store();
    if let Some(live) = store.snapshot()?.runs.remove(&run) {
        let Some(live) = live.tracks.get(&marks) else { return Ok(None) };
        return newest_take(&live.reads(store.cache().clone())?, live.stable_items());
    }
    let held = store.read_run(run)?;
    let reads = held.chain_of(marks).event_reads(marks)?;
    let end = reads.end_ordinal();
    newest_take(&reads, end)
}

/// The newest capture `reads` tells of before the ordinal `end`.
fn newest_take(reads: &EventReads<'_>, end: u64) -> Result<Option<LogicTakeOwned>, StoreError> {
    let from = end.saturating_sub(MARKS_MAX.get()).max(reads.first_ordinal().unwrap_or(end));
    for item in reads.iter_items(from..end).rev() {
        // a mark of a later version is passed over
        if let Ok(mark) = LogicMarkOwned::from_ww_bytes_owned(&item?.payload)
            && let LogicWhatOwned::Taken(take) = mark.what
        {
            return Ok(Some(take));
        }
    }
    Ok(None)
}

/// So many `channels`, by the numbers and names of `take` where it tells of just as many.
fn named(channels: Count<Channel, u16>, take: Option<&LogicTakeOwned>) -> Vec<Named> {
    match take.filter(|take| take.lines.len() == usize::from(channels.get())) {
        Some(take) => take
            .lines
            .iter()
            .map(|line| Named {
                number: Index::new(u16::from(line.channel.get())),
                name: line.name.as_str().to_owned(),
            })
            .collect(),
        None => (0..channels.get()).map(|at| Named { number: Index::new(at), name: String::new() }).collect(),
    }
}
