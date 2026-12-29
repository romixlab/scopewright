//! What the text holds: its table, and what was guessed of it and why.

use super::plan::Plan;
use eventfull_reader_module::api::{FoundOwned, LeftOutOwned, PartOwned, PartShapeOwned};
use eventfull_reader_module::tables::{ColumnAt, NoteLevel, NoteOwned, Place, name};
use sw_import_csv::{ColumnIndex, DateForm, Decimal, Dialect, Kind, Quote, Reason, Role, Separator, Sureness};

/// The table, which is the only part.
pub(super) const TABLE: Place = Place::Table(0);

/// The most notes on columns. With names and units of 4096 columns their texts stay within what a message holds.
const COLUMN_NOTES_MAX: usize = 512;

/// What the file named `file_name` holds.
pub(super) fn found(file_name: &str, plan: &Plan) -> FoundOwned {
    let stem = file_name.rsplit_once('.').map_or(file_name, |(stem, _)| stem);
    let stem = name(stem);
    let part = PartOwned {
        name: if stem.trim().is_empty() { "Table".to_owned() } else { stem },
        conditions: vec![],
        // known only once the text is read
        shape: PartShapeOwned::Table { columns: plan.columns.clone(), rows: None },
    };
    let mut notes = notes_of_text(plan);
    notes.extend(notes_of_columns(plan));
    FoundOwned {
        parts: vec![part],
        notes,
        left_out: left_out(plan),
        ..FoundOwned::default()
    }
}

/// A note on a guess; None for what was set, which has no reason.
fn guessed(place: Place, what: &str, reason: &Reason) -> Option<NoteOwned> {
    let level = match reason.sure {
        Sureness::Sure | Sureness::Likely => NoteLevel::Told,
        Sureness::Open => NoteLevel::Doubtful,
    };
    (!reason.text.is_empty()).then(|| NoteOwned { level, place, text: format!("{what}: {reason}.") })
}

fn notes_of_text(plan: &Plan) -> Vec<NoteOwned> {
    let (dialect, layout, why) = (plan.choices.dialect, plan.choices.layout, &plan.why);
    let separator = match dialect.separator {
        Separator::Comma => "Commas stand between the cells",
        Separator::Semicolon => "Semicolons stand between the cells",
        Separator::Tab => "Tabs stand between the cells",
        Separator::Pipe => "Vertical bars stand between the cells",
        Separator::Spaces => "Spaces stand between the cells",
    };
    let quote = match dialect.quote {
        Quote::Double => "A cell may stand between double quotes",
        Quote::Single => "A cell may stand between apostrophes",
        Quote::Off => "A quote is a character like any other",
    };
    let head = match layout.head {
        Some(line) => format!("Line {} has the names", line.get()),
        None => "No line has the names".to_owned(),
    };
    let units = match layout.units {
        Some(line) => format!("Line {} has the units", line.get()),
        None => "No line of its own has the units".to_owned(),
    };
    let notes = [
        guessed(TABLE, &format!("The text is read as {}", dialect.encoding), &why.encoding),
        guessed(TABLE, separator, &why.separator),
        guessed(TABLE, quote, &why.quote),
        guessed(TABLE, &numbers(dialect), &why.decimal),
        guessed(TABLE, &head, &why.head),
        guessed(TABLE, &units, &why.units),
    ];
    notes.into_iter().flatten().collect()
}

/// `Numbers have a decimal comma, and '.' groups their digits`.
fn numbers(dialect: Dialect) -> String {
    let decimal = match dialect.decimal {
        Decimal::Point => "Numbers have a decimal point",
        Decimal::Comma => "Numbers have a decimal comma",
    };
    match dialect.grouping {
        Some(group) => format!("{decimal}, and {group:?} groups their digits"),
        None => decimal.to_owned(),
    }
}

/// The notes on columns, each at its column. Where there are too many, those a person has to look at come first.
fn notes_of_columns(plan: &Plan) -> Vec<NoteOwned> {
    let columns = (0..).zip(plan.choices.columns.iter().zip(&plan.why.columns));
    let kept = columns.filter_map(|(at, both)| Some((at, place(plan, ColumnIndex::new(at))?, both)));
    let mut notes: Vec<_> = kept
        .flat_map(|(at, place, (column, why))| {
            let times = plan.times.as_ref().filter(|times| times.column.get() == at);
            [
                guessed(place, kind(column.kind), &why.kind),
                guessed(place, &role(&column.role), &why.role),
                times.and_then(|times| guessed(place, "It says when each row was taken", &times.why)),
            ]
        })
        .flatten()
        .collect();
    if notes.len() > COLUMN_NOTES_MAX {
        // the order of the others stays
        notes.sort_by_key(|note| note.level != NoteLevel::Doubtful);
        let more = notes.len() - COLUMN_NOTES_MAX;
        notes.truncate(COLUMN_NOTES_MAX);
        let text = format!("{more} more guesses of kinds and roles of columns are not told here.");
        notes.push(NoteOwned { level: NoteLevel::Told, place: TABLE, text });
    }
    notes
}

/// The place of a column of the file in what was found; None where it is not kept.
pub(super) fn place(plan: &Plan, column: ColumnIndex) -> Option<Place> {
    plan.place(column).map(|column| Place::Column(ColumnAt { table: 0, column }))
}

fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "It holds numbers",
        Kind::Text => "It holds text",
        Kind::Date(DateForm::Iso) => "It holds dates, the year first",
        Kind::Date(DateForm::DayFirst) => "It holds dates, the day first",
        Kind::Date(DateForm::MonthFirst) => "It holds dates, the month first",
        Kind::Date(DateForm::UnixSeconds) => "It holds dates as seconds since 1970",
        Kind::Date(DateForm::UnixMillis) => "It holds dates as milliseconds since 1970",
    }
}

fn role(role: &Role) -> String {
    match role {
        Role::Independent => "It was set, and the others follow it".to_owned(),
        Role::Measured => "It was measured".to_owned(),
        Role::Label => "It names the rows".to_owned(),
        Role::ErrorOf(of) => format!("It is the error of {of:?}"),
    }
}

/// What of the text no row will have.
fn left_out(plan: &Plan) -> Vec<LeftOutOwned> {
    let layout = plan.choices.layout;
    let mut left_out = Vec::new();
    let of_table = [layout.head, layout.units].into_iter().flatten().count() as u64;
    if layout.first.get() > 1 + of_table {
        let first = layout.first.get();
        left_out.push(format!("What stands above the first row, line {first}, beside the names and the units."));
    }
    if let Some(comment) = plan.choices.dialect.comment.filter(|_| plan.given.comment.is_guess()) {
        left_out.push(format!("Lines that begin with {comment:?}: they are taken for comments."));
    }
    left_out.into_iter().map(|text| LeftOutOwned { text, at: None }).collect()
}
