//! The lanes of several tracks opened for one file: the frames of CAN buses (CAN-3) and the levels of pins (GPIO-3).
//! Each has a small table too, for a preview and the clipboard.

use crate::{OpenError, Origin, about};
use eventfull_export_base::{Column, Head, Kind, Rows, Source, SourceError, Value};
use sw_api_types::{TrackId, TrackRef};
use sw_can::id_text;
use sw_can::log::{Frames, LogOrigin, is_frames};
use sw_capture::{Captures, DEVICE_DIMENSION};
use sw_gpio::levels::{Levels, LevelsOrigin, Signal, SignalLevel, is_levels};
use sw_session_api::{ExportRefused, FramesExportOwned, LevelsExportOwned};
use ww_tape::TrackDefOwned;

/// Why a track is no log of frames.
const NO_FRAMES: &str = "A log of frames needs the frames of a CAN bus.";
/// Why a track has no levels.
const NO_LEVELS: &str = "Levels need the edges of a pin. Export items such as bytes to a table, for example as CSV.";

/// Why `track` is not exported as a log of frames; `None`: it can.
pub(crate) fn frames_off(captures: &Captures, track: TrackId) -> Option<&'static str> {
    (!is(captures, track, is_frames)).then_some(NO_FRAMES)
}

/// Why `track` is not exported as levels; `None`: it can.
pub(crate) fn levels_off(captures: &Captures, track: TrackId) -> Option<&'static str> {
    (!is(captures, track, is_levels)).then_some(NO_LEVELS)
}

/// Whether the lane of `track` is of a kind.
fn is(captures: &Captures, track: TrackId, kind: fn(&TrackDefOwned) -> bool) -> bool {
    captures.lane_def(track).ok().flatten().is_some_and(|def| kind(&def))
}

/// The definitions of `tracks`, at least one and each of a kind.
fn defs(captures: &Captures, tracks: &[TrackRef], kind: fn(&TrackDefOwned) -> bool) -> Result<Vec<TrackDefOwned>, OpenError> {
    let wrong = || OpenError::Refused(ExportRefused::WrongTrack);
    let def = |track: &TrackRef| {
        let def = captures.lane_def(track.track).map_err(OpenError::Lane)?;
        def.filter(kind).ok_or_else(wrong)
    };
    if tracks.is_empty() {
        Err(wrong())
    } else {
        tracks.iter().map(def).collect()
    }
}

/// Whether the lanes `asked` names hold frames.
pub(crate) fn check_frames(captures: &Captures, asked: &FramesExportOwned) -> Result<(), OpenError> {
    defs(captures, &asked.tracks, is_frames).map(|_| ())
}

/// Whether the lanes `asked` names hold edges.
pub(crate) fn check_levels(captures: &Captures, asked: &LevelsExportOwned) -> Result<(), OpenError> {
    defs(captures, &asked.tracks, is_levels).map(|_| ())
}

/// The value of dimension `name` of `def`; none for a track without it.
fn dimension<'d>(def: &'d TrackDefOwned, name: &str) -> Option<&'d str> {
    def.dimensions
        .iter()
        .find(|dimension| dimension.name == name)
        .map(|dimension| dimension.value.as_str())
}

/// The frames `asked` names in `captures`, which come from `origin`.
pub(crate) fn open_frames(captures: &Captures, asked: &FramesExportOwned, origin: &Origin) -> Result<Frames, OpenError> {
    let defs = defs(captures, &asked.tracks, is_frames)?;
    let buses: Vec<String> = defs
        .iter()
        .map(|def| dimension(def, sw_can::BUS_DIMENSION).unwrap_or(&def.label).to_owned())
        .collect();
    let span = about::span(asked.span)?;
    let origin = LogOrigin {
        title: format!("{} frames", buses.join(", ")),
        facts: about::facts(&buses, span, origin),
        buses,
        time: about::clock(captures),
    };
    Frames::open(captures, &ids(&asked.tracks), span, origin).map_err(OpenError::Lane)
}

/// The levels `asked` names in `captures`, which come from `origin`.
pub(crate) fn open_levels(captures: &Captures, asked: &LevelsExportOwned, origin: &Origin) -> Result<Levels, OpenError> {
    let defs = defs(captures, &asked.tracks, is_levels)?;
    let labels: Vec<String> = defs.iter().map(|def| def.label.clone()).collect();
    let signal = |def: &TrackDefOwned| Signal {
        name: def.label.clone(),
        scope: dimension(def, DEVICE_DIMENSION).unwrap_or_default().to_owned(),
    };
    let span = about::span(asked.span)?;
    let origin = LevelsOrigin {
        title: format!("{} levels", labels.join(", ")),
        signals: defs.iter().map(signal).collect(),
        time: about::clock(captures),
        facts: about::facts(&labels, span, origin),
    };
    Levels::open(captures, &ids(&asked.tracks), span, origin).map_err(OpenError::Lane)
}

/// The tracks alone: every run on their lanes is read.
fn ids(tracks: &[TrackRef]) -> Vec<TrackId> {
    tracks.iter().map(|track| track.track).collect()
}

/// A column of a small table.
fn column(name: &str, description: &str, kind: Kind) -> Column {
    Column {
        name: name.to_owned(),
        unit: String::new(),
        description: description.to_owned(),
        kind,
    }
}

/// Lanes as a table: its head, and what gives the next row.
struct LaneTable<N> {
    head: Head,
    next: N,
}

impl<N: FnMut() -> Result<Option<[Value; 4]>, SourceError>> Source for LaneTable<N> {
    fn head(&self) -> &Head {
        &self.head
    }

    fn next(&mut self, rows: &mut Rows) -> Result<(), SourceError> {
        while rows.room() > 0 {
            let Some(row) = (self.next)()? else { break };
            rows.push(row.into_iter().take(self.head.columns().len()))?;
        }
        Ok(())
    }
}

/// `frames` as a table: when, on which bus, its identifier and its data.
pub(crate) fn frames_table(mut frames: Frames) -> Result<Box<dyn Source>, OpenError> {
    let columns = vec![
        column("Time", "The start of the frame", Kind::Time),
        column("Bus", "The bus it was received on", Kind::Text { chars_max: None }),
        column("Identifier", "In hex: 3 digits when standard, 8 when extended", Kind::Text { chars_max: None }),
        column("Data", "Its data bytes", Kind::Bytes { bytes_max: Some(64) }),
    ];
    let of = frames.head().clone();
    let head = Head::new(of.title, columns).and_then(|head| head.with_facts(of.facts));
    let next = move || {
        let row = frames.next_frame()?.map(|frame| {
            let received = frame.received.frame;
            let bus = of.buses.get(frame.bus).cloned().unwrap_or_default();
            let data = Value::Bytes(received.data.to_vec());
            [
                Value::Time(frame.span.start()),
                Value::Text(bus),
                Value::Text(id_text(received.id)),
                data,
            ]
        });
        Ok(row)
    };
    Ok(Box::new(LaneTable { head: head.map_err(OpenError::Table)?.with_time(of.time), next }))
}

/// `levels` as a table: when, which signal, and the level from then on.
pub(crate) fn levels_table(mut levels: Levels) -> Result<Box<dyn Source>, OpenError> {
    let columns = vec![
        column("Time", "When the level changed", Kind::Time),
        column("Signal", "The pin", Kind::Text { chars_max: None }),
        column(
            "Level",
            "The level from then on; not recorded where nothing tells it",
            Kind::Text { chars_max: None },
        ),
    ];
    let of = levels.head().clone();
    let head = Head::new(of.title, columns).and_then(|head| head.with_facts(of.facts));
    let next = move || {
        let row = levels.next_change()?.map(|change| {
            let signal = of.signals.get(change.signal).map(|signal| signal.name.clone()).unwrap_or_default();
            let level = match change.level {
                SignalLevel::High => Value::Text("high".to_owned()),
                SignalLevel::Low => Value::Text("low".to_owned()),
                SignalLevel::Unknown => Value::NotRecorded,
            };
            [Value::Time(change.at), Value::Text(signal), level, Value::Empty]
        });
        Ok(row)
    };
    Ok(Box::new(LaneTable { head: head.map_err(OpenError::Table)?.with_time(of.time), next }))
}
