//! Any track as a table: what a format of tables writes of samples, frames, levels and spectrograms, and what a preview shows.

use crate::OpenError;
use eventfull_export_host::api::{CanFramesOwned, ColumnOwned, DataOwned, Kind, Level, LevelsOwned, Role, ShapeOwned, TrackOwned};
use eventfull_export_host::{Cell, GridTable, Rows, SamplesTable, Source, SourceError};

/// Most bytes of a CAN frame.
const FRAME_BYTES_MAX: u32 = 64;

/// `source` as a table; one that is a table as it is.
pub(crate) fn table(source: Box<dyn Source>) -> Result<Box<dyn Source>, OpenError> {
    let of = source.track();
    let (columns, names) = match &of.shape {
        ShapeOwned::Samples { .. } => return Ok(Box::new(SamplesTable::new(source).map_err(OpenError::Table)?)),
        ShapeOwned::Grid { .. } => return Ok(Box::new(GridTable::new(source).map_err(OpenError::Grid)?)),
        ShapeOwned::CanFrames { buses, .. } => (frame_columns(), buses.clone()),
        ShapeOwned::Levels { signals, .. } => (level_columns(), signals.clone()),
        // recorded blocks are no table: a format of tables refuses them
        ShapeOwned::Table { .. } | ShapeOwned::SampleBlocks { .. } | ShapeOwned::SignalBlocks { .. } | ShapeOwned::Unknown(_) => {
            return Ok(source);
        }
    };
    let track = TrackOwned {
        shape: ShapeOwned::Table { columns: columns.clone(), rows: of.shape.length() },
        ..of.clone()
    };
    Ok(Box::new(LaneTable { rows: Rows::new(&columns), track, names, source }))
}

/// A column of a small table.
fn column(name: &str, description: &str, (role, kind): (Role, Kind)) -> ColumnOwned {
    ColumnOwned {
        name: name.to_owned(),
        unit: String::new(),
        description: description.to_owned(),
        role,
        kind,
    }
}

/// The columns of frames: when, on which bus, the identifier and the data.
fn frame_columns() -> Vec<ColumnOwned> {
    let text = (Role::Value, Kind::Text { chars_max: None });
    vec![
        column("Time", "The start of the frame", (Role::Start, Kind::Time)),
        column("Bus", "The bus it was received on", text),
        column("Identifier", "In hex: 3 digits when standard, 8 when extended", text),
        column("Data", "Its data bytes", (Role::Value, Kind::Bytes { bytes_max: Some(FRAME_BYTES_MAX) })),
    ]
}

/// The columns of levels: when, which signal, and the level from then on.
fn level_columns() -> Vec<ColumnOwned> {
    let text = (Role::Value, Kind::Text { chars_max: None });
    vec![
        column("Time", "When the level changed", (Role::Start, Kind::Time)),
        column("Signal", "The pin", text),
        column("Level", "The level from then on; not recorded where nothing tells it", text),
    ]
}

/// Frames or levels as a table.
struct LaneTable {
    track: TrackOwned,
    /// The buses or signals.
    names: Vec<String>,
    rows: Rows,
    source: Box<dyn Source>,
}

impl Source for LaneTable {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        // A block of these is small: its rows are one block too.
        match self.source.next()? {
            Some(DataOwned::CanFrames(frames)) => frame_rows(&mut self.rows, &self.names, &frames)?,
            Some(DataOwned::Levels(levels)) => level_rows(&mut self.rows, &self.names, &levels)?,
            Some(_) => return Err("a block of another kind than its track".into()),
            None => return Ok(None),
        }
        Ok(self.rows.take())
    }

    fn losses(&self) -> Vec<eventfull_export_host::api::LossOwned> {
        self.source.losses()
    }
}

/// The name of bus or signal `at`.
fn name(names: &[String], at: u16) -> Cell<'_> {
    names.get(usize::from(at)).map_or(Cell::NotRecorded, |name| Cell::Text(name))
}

/// Adds a row for each of `frames`.
fn frame_rows(rows: &mut Rows, buses: &[String], frames: &CanFramesOwned) -> Result<(), SourceError> {
    let mut start = 0;
    let about = frames.ids.iter().zip(&frames.flags).zip(&frames.ends);
    for ((tick, bus), ((id, flags), end)) in frames.ticks.iter().zip(&frames.buses).zip(about) {
        let id = if flags.extended {
            format!("0x{id:08X}")
        } else {
            format!("0x{id:03X}")
        };
        let end = usize::try_from(*end)?;
        let data = frames.bytes.get(start..end).unwrap_or_default();
        start = end;
        rows.push(&[Cell::Time(*tick), name(buses, *bus), Cell::Text(&id), Cell::Bytes(data)])?;
    }
    Ok(())
}

/// Adds a row for each of `levels`.
fn level_rows(rows: &mut Rows, signals: &[String], levels: &LevelsOwned) -> Result<(), SourceError> {
    for ((tick, signal), level) in levels.ticks.iter().zip(&levels.signals).zip(&levels.levels) {
        let level = match level {
            Level::High => Cell::Text("high"),
            Level::Low => Cell::Text("low"),
            _ => Cell::NotRecorded,
        };
        rows.push(&[Cell::Time(*tick), name(signals, *signal), level])?;
    }
    Ok(())
}
