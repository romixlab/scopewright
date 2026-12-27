//! What lies on the Data page of the made project: a table, a table nobody finished, a grid, a text and a picture.

use crate::Failed;
use crate::runs::STARTED;
use eventfull_core::{Actor, ActorId, ProducerOwned, RunRecordOwned};
use eventfull_dataset::{
    Axis, Column, ColumnKind, Columns, Condition, Conditions, Date, NewGrid, NewTable, Parts, Quantity, TableWriter, Unit, Values,
    write_grid,
};
use std::sync::Arc;
use sw_capture::eventfull_store::Store;
use sw_data::files::FileWriter;
use ww_version::{FullVersionOwned, VersionOwned};

/// How many rows the table has.
pub const TABLE_ROWS: usize = 6;
/// What the text file holds.
pub const TEXT: &[u8] = b"Bench 3, the probe on the left.\n";
/// What the picture holds: the first bytes of a PNG.
pub const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
/// Who writes.
const BY: Actor = Actor { id: ActorId(0), session: 0 };
/// Nanoseconds a day.
const DAY: i64 = 86_400_000_000_000;

/// The cell of the grid at `x` and `y`; NaN for the one that is missing.
pub fn level(x: u32, y: u32) -> f64 {
    if (x, y) == (1, 2) { f64::NAN } else { f64::from(x * 10 + y) }
}

/// Puts every entry into `store`.
pub(crate) fn entries(store: &Arc<Store>) -> Result<(), Failed> {
    table(store, "data/sweeps/gain")?.finish()?;
    // its writer goes away
    drop(table(store, "data/sweeps/open")?);
    grid(store)?;
    for (path, bytes) in [("files/note.txt", TEXT), ("files/dot.png", PICTURE)] {
        let mut file = FileWriter::begin(store, path, false).map_err(refused)?;
        file.write(bytes).map_err(refused)?;
        file.finish(BY, None).map_err(refused)?;
    }
    Ok(())
}

fn refused(error: impl core::fmt::Debug) -> Failed {
    format!("the project refused a file: {error:?}").into()
}

fn record() -> RunRecordOwned {
    RunRecordOwned {
        producer: ProducerOwned {
            id: "made".into(),
            version: FullVersionOwned::new("sw_py_testkit".into(), VersionOwned::new(0, 1, 0)),
            git_sha: String::new(),
        },
        settings: None,
        inputs: Vec::new(),
        covers: None,
        covers_parts: Vec::new(),
        application: None,
        aliases: Vec::new(),
    }
}

/// A table at `path`: row n at 1000·n Hz, its gain missing in row 2, its remark in row 3.
fn table(store: &Store, path: &str) -> Result<TableWriter, Failed> {
    let columns = vec![
        Column::number("frequency", "Hz"),
        Column::number("gain", "dB"),
        Column::new("remark", ColumnKind::Text),
        Column::new("day", ColumnKind::Date),
    ];
    let mut writer = TableWriter::create(
        store,
        NewTable {
            path: path.to_owned(),
            replace: false,
            columns: Columns::new(columns)?,
            conditions: Conditions::new(vec![Condition::number("supply", 3.3, "V"), Condition::text("board", "B3")])?,
            note: String::new(),
            by: BY,
            record: record(),
        },
    )?;
    let rows = 0..TABLE_ROWS;
    let gain = |row: usize| if row == 2 { f64::NAN } else { -(row as f64) / 2.0 };
    writer.append(vec![
        Values::Numbers(rows.clone().map(|row| row as f64 * 1_000.0).collect()),
        Values::Numbers(rows.clone().map(gain).collect()),
        Values::Texts(rows.clone().map(|row| (row != 3).then(|| format!("row {row}").into())).collect()),
        Values::Dates(rows.map(|row| Some(Date::from_raw(STARTED + row as i64 * DAY))).collect()),
    ])?;
    Ok(writer)
}

/// The grid `data/maps/level`: 3 by 4 cells of [level].
fn grid(store: &Store) -> Result<(), Failed> {
    let new = NewGrid {
        path: "data/maps/level".to_owned(),
        replace: false,
        axes: vec![
            Axis::regular("x", "mm", 0.0, 0.5, 3)?,
            Axis::listed("y", "mm", &[0.0, 1.0, 3.0, 10.0])?,
        ],
        quantities: vec![(Quantity { name: "level".to_owned(), unit: Unit::from("dB") }, Parts::One)],
        conditions: Conditions::default(),
        note: String::new(),
        by: BY,
        record: record(),
    };
    write_grid(store, new, |_, cells| {
        let side = |axis: usize| cells.at(axis).map_or(0..0, |places| places.start.get()..places.end.get());
        Ok(side(0).flat_map(|x| side(1).map(move |y| level(x, y))).collect())
    })?;
    Ok(())
}
