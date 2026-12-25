//! What a step made, as a try answers it: the first of each kind, clean and within the size of a reply.

use super::given::Given;
use super::text::{ITEMS_BYTES_MAX, Room, count, said, short};
use eventfull_dataset::{Cell, Column, ColumnKind, DatasetError, RowIndex, TableSource as _};
use eventfull_step_api::{FigureOwned, FindingsOwned, Relation, Rows};
use eventfull_table_api::{BandOwned, MarkAt, MarkOwned, Measure, NoteLevel, NoteOwned, Place};
use sw_data::steps::{Made, MadeTable};
use sw_data_api::{
    ColumnPlace, StepKind, StepRefOwned, TRY_COLUMNS_MAX, TRY_ROWS_SHOWN_MAX, TryBandOwned, TryCellOwned, TryColumnMadeOwned,
    TryFigureOwned, TryLeftOut, TryLevel, TryMarkOwned, TryMeasure, TryNoteOwned, TryPlace, TryRelation, TryResultOwned, TryRowOwned,
    TryTableMadeOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index};

/// What an answer says of what stays of a try.
const KEPT: &str = "nothing: a try adds no table and no step to the project";

/// The parts of the room of an answer that notes, figures, bands and marks may take, in twelfths. The tables have the rest,
/// and each has what those before it left.
const NOTES_PART: usize = 3;
const FIGURES_PART: usize = 2;
const BANDS_PART: usize = 2;
const MARKS_PART: usize = 1;
const PARTS: usize = 12;

/// What `step` made of the tables `given`, with the first `rows` rows of each table.
///
/// # Errors
///
/// A table that cannot be read.
pub(super) fn answer(step: StepRefOwned, given: &Given, made: &Made, rows: usize) -> Result<TryResultOwned, DatasetError> {
    let FindingsOwned { bands, marks, figures, notes } = &made.findings;
    let share = |parts: usize| ITEMS_BYTES_MAX / PARTS * parts;
    let mut room = Room::new(share(NOTES_PART));
    let (notes, notes_left) = room.first(notes.iter().map(note));
    room.add(share(FIGURES_PART));
    let (figures, figures_left) = room.first(figures.iter().map(figure));
    room.add(share(BANDS_PART));
    let (bands, bands_left) = room.first(bands.iter().map(|found| band(given, found)));
    room.add(share(MARKS_PART));
    let (marks, marks_left) = room.first(marks.iter().map(|found| mark(given, found)));
    room.add(share(PARTS - NOTES_PART - FIGURES_PART - BANDS_PART - MARKS_PART));
    let shown = made.tables.len().min(sw_data_api::TRY_TABLES_MAX);
    let mut tables = Vec::new();
    for (at, table) in made.tables.iter().take(shown).enumerate() {
        let mut own = room.part(shown - at);
        tables.push(self::table(given, table, rows, &mut own)?);
        own.give_back(&mut room);
    }
    Ok(TryResultOwned {
        step,
        kept: short(KEPT),
        notes,
        figures,
        bands,
        marks,
        tables: MaxLen::new(tables).expect("at most as many were taken"),
        left_out: TryLeftOut {
            notes: notes_left,
            figures: figures_left,
            bands: bands_left,
            marks: marks_left,
            tables: count(made.tables.len() - shown),
        },
    })
}

/// The first `rows` rows of `made`, as far as `room` goes.
fn table(given: &Given, made: &MadeTable, rows: usize, room: &mut Room) -> Result<TryTableMadeOwned, DatasetError> {
    let all = made.table.columns();
    // the rows need room too
    let mut head = room.part(2);
    let described = all.iter().zip(&made.relations).map(|(column, relation)| self::column(given, column, *relation));
    let (columns, columns_left_out) = head.first::<_, TRY_COLUMNS_MAX>(described);
    head.give_back(room);
    let total = made.table.row_count().get();
    let wanted = u64::try_from(rows.min(TRY_ROWS_SHOWN_MAX)).unwrap_or(u64::MAX).min(total);
    let mut places = all.places();
    places.truncate(columns.len());
    let page = made.table.rows(&places, RowIndex::new(0)..RowIndex::new(wanted))?;
    let row = |at: usize| {
        let cells = places.iter().map(|column| cell(page.cell(*column, at))).collect();
        TryRowOwned { cells: MaxLen::new(cells).expect("as many cells as columns") }
    };
    let (rows, _) = room.first::<_, TRY_ROWS_SHOWN_MAX>((0..page.len()).map(row));
    let shown = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    Ok(TryTableMadeOwned {
        says_name: said(&made.name),
        rows_of: match made.rows {
            Rows::Of { table } => Some(Index::new(given.table(table))),
            Rows::Own { .. } | Rows::Unknown(_) => None,
        },
        columns,
        columns_left_out,
        rows,
        rows_left_out: Count::new(total.saturating_sub(shown)),
    })
}

fn column(given: &Given, column: &Column, relation: Relation) -> TryColumnMadeOwned {
    TryColumnMadeOwned {
        says_name: said(&column.name),
        says_unit: said(column.unit.symbol()),
        kind: match column.kind {
            ColumnKind::Number { .. } => StepKind::Number,
            ColumnKind::Date => StepKind::Date,
            ColumnKind::Text | ColumnKind::Choice(_) => StepKind::Text,
            ColumnKind::Time(_) => StepKind::Other,
        },
        is: match relation {
            Relation::New | Relation::Unknown(_) => TryRelation::New,
            Relation::Replaces(at) => TryRelation::Replaces(given.place(at)),
            Relation::TakenFrom(at) => TryRelation::TakenFrom(given.place(at)),
            Relation::Over(at) => TryRelation::Over(given.place(at)),
        },
    }
}

fn cell(cell: Option<Cell<'_>>) -> TryCellOwned {
    match cell {
        Some(Cell::Number(number)) => TryCellOwned::Number(number),
        Some(Cell::Text(text)) => TryCellOwned::Says(said(text)),
        Some(Cell::Date(date)) => TryCellOwned::Date(date),
        Some(Cell::Missing | Cell::Time(_)) | None => TryCellOwned::Missing,
    }
}

fn note(note: &NoteOwned) -> TryNoteOwned {
    TryNoteOwned {
        level: match note.level {
            NoteLevel::Told => TryLevel::Told,
            // one this version does not know is better looked at
            NoteLevel::Doubtful | NoteLevel::Unknown(_) => TryLevel::Doubtful,
            NoteLevel::Failed => TryLevel::Failed,
        },
        about: place(note.place),
        says_text: said(&note.text),
    }
}

fn figure(figure: &FigureOwned) -> TryFigureOwned {
    TryFigureOwned {
        says_name: said(&figure.name),
        says_unit: said(&figure.unit),
        about: place(figure.place),
        number: measure(figure.number),
    }
}

fn band(given: &Given, band: &BandOwned) -> TryBandOwned {
    TryBandOwned {
        says_name: said(&band.name),
        of: given.place(band.of),
        place: measure(band.place),
        width: measure(band.width),
        height: measure(band.height),
        area: measure(band.area),
    }
}

fn mark(given: &Given, mark: &MarkOwned) -> TryMarkOwned {
    let (from, to) = match mark.at {
        MarkAt::Point(at) => (at, None),
        MarkAt::Region(region) => (region.from, Some(region.to)),
        // the host refused one it does not know
        MarkAt::Unknown(_) => (f64::NAN, None),
    };
    TryMarkOwned {
        says_name: said(&mark.name),
        across: given.place(mark.across),
        from,
        to,
    }
}

const fn measure(measure: Measure) -> TryMeasure {
    TryMeasure { value: measure.value, error: measure.error }
}

/// What a note or a figure is about. Its places count in what came out.
fn place(place: Place) -> TryPlace {
    match place {
        Place::All | Place::Unknown(_) => TryPlace::All,
        Place::Table(table) => TryPlace::Table(Index::new(table)),
        Place::Column(at) => TryPlace::Column(ColumnPlace { table: Index::new(at.table), column: Index::new(at.column) }),
        Place::Band(band) => TryPlace::Band(Index::new(band)),
    }
}
