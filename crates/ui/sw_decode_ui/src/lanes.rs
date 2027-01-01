//! The digital lanes of the project whose channels a decoder of lines can read, each channel with its number on the device
//! and its name, where the capture kept them.

use std::collections::BTreeMap;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::SourceInfoOwned;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{JoinedReads, StoreError};
use sw_capture::{Captures, DEVICE_DIMENSION, RunId, RunWithLate, TrackId};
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
    let run = RunWithLate::open(captures.store(), run)?;
    let Some(reads) = run.events(marks)? else { return Ok(None) };
    let end = run.settled_end(marks, &reads)?;
    newest_take(&reads, end)
}

/// The newest capture `reads` tells of before the place `end`.
fn newest_take(reads: &JoinedReads<'_>, end: u64) -> Result<Option<LogicTakeOwned>, StoreError> {
    let from = end.saturating_sub(MARKS_MAX.get()).max(reads.first().unwrap_or(end));
    for item in reads.iter_items(from..end)?.rev() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::logic::{LOGIC_MARK_PATH, LogicLineOwned, LogicWayOwned};
    use sw_late_testkit::{LateTrack, of_items};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::{Hertz, Nanos};

    /// The mark `what` at `at`.
    fn mark(at: i64, what: LogicWhatOwned) -> Vec<u8> {
        let mark = LogicMarkOwned { start: Nanos::new(at), end: Nanos::new(at), what };
        mark.to_ww_bytes_owned().expect("a mark encodes")
    }

    /// A capture of the one line called `name`.
    fn take(name: &str) -> LogicWhatOwned {
        let line = LogicLineOwned {
            channel: Index::new(4),
            name: MaxLen::new(name.to_owned()).expect("short"),
        };
        LogicWhatOwned::Taken(LogicTakeOwned {
            way: LogicWayOwned::Stream,
            lines: MaxLen::new(vec![line]).expect("one"),
            rate_asked: Hertz::mega(1_u32),
            rate: Hertz::mega(1_u32),
            threshold: None,
            samples: Count::new(0),
            ended: None,
        })
    }

    #[test]
    fn a_capture_told_late_names_the_channels() {
        let mut made = LateTrack::new(&of_items(LOGIC_MARK_PATH));
        made.push(10, &mark(10, take("old")));
        made.push(30, &mark(30, LogicWhatOwned::Triggered));
        made.push_late(20, &mark(20, take("new")));
        let names = |captures: &Captures, of: (RunId, TrackId)| {
            let take = take_of(captures, of).expect("the track reads");
            named(Count::new(1), take.as_ref())
                .into_iter()
                .map(|channel| (channel.number.get(), channel.name))
                .collect::<Vec<_>>()
        };
        let expected = [(4, "new".to_owned())];
        assert_eq!(names(&made.captures, (made.run, made.track)), expected);
        let made = made.close();
        assert_eq!(names(&made.captures, (made.run, made.track)), expected, "after the run closed");
    }
}
