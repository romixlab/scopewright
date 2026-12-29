//! A table typed in: a name, columns with units, and rows as text.

use super::{Done, Sent, line, name, path_under, text};
use egui::{TextEdit, Ui};
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataRoot};
use sw_api::sw_data_api::{
    CellKindOwned, ColumnNameOwned, ColumnRoleOwned, DATA_NAME_MAX, Data as _, DataCellOwned, DataError, NewCellsOwned, NewColumnOwned,
    NewDatasetOwned, NewRowOwned, NewShapeOwned, ROWS_PAGE_MAX, TableError, UNIT_MAX,
};
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Spec;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip, UiExt as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// Most columns typed here; a wider table is imported.
const TYPED_COLUMNS_MAX: usize = 32;
/// Most characters of the rows typed.
const ROWS_TEXT_MAX: usize = 262_144;
/// The width of a column's name.
const NAME_POINTS: f32 = 130.0;
/// The width of its unit.
const UNIT_POINTS: f32 = 60.0;

/// What is typed of one column.
#[derive(Default)]
struct TypedColumn {
    name: String,
    unit: String,
}

/// What is typed of a table.
pub(super) struct TypedTable {
    path: String,
    columns: Vec<TypedColumn>,
    rows: String,
}

impl Default for TypedTable {
    fn default() -> Self {
        Self {
            path: String::new(),
            columns: vec![TypedColumn::default(), TypedColumn::default()],
            rows: String::new(),
        }
    }
}

/// The label of the field for its name.
pub(super) const TABLE_NAME: &str = "Name of the table";

/// A table as it is made: what `data.create` takes, and its rows.
#[derive(Debug, PartialEq)]
pub(super) struct Made {
    new: NewDatasetOwned,
    rows: Vec<NewRowOwned>,
}

impl TypedTable {
    /// Draws the fields; whether one was changed.
    pub(super) fn ui(&mut self, ui: &mut Ui) -> bool {
        let mut is_changed = line(ui, TABLE_NAME, "A / makes a folder: sweeps/efficiency", &mut self.path);
        ui.muted_label("Columns, each with its unit");
        let mut removed = None;
        for (at, column) in self.columns.iter_mut().enumerate() {
            let place = at.saturating_add(1);
            ui.horizontal(|ui| {
                is_changed |= cell(ui, (at, format!("Name of column {place}")), NAME_POINTS, &mut column.name);
                is_changed |= cell(ui, (at, format!("Unit of column {place}")), UNIT_POINTS, &mut column.unit);
                let remove =
                    ActionButton::icon(ph::X, format!("Remove column {place}"), "Takes the column out of this form; the rows stay");
                if ui.add(remove).clicked() {
                    removed = Some(at);
                }
            });
        }
        if let Some(at) = removed {
            self.columns.remove(at);
            is_changed = true;
        }
        let full = (self.columns.len() >= TYPED_COLUMNS_MAX).then(|| format!("At most {TYPED_COLUMNS_MAX} here: import a wider table"));
        if ui
            .add(ActionButton::new("Add a column", "One more column at the right").disabled_because(full))
            .clicked()
        {
            self.columns.push(TypedColumn::default());
            is_changed = true;
        }
        let about =
            "One row a line, its cells apart by a tab, a semicolon or a comma, a point before the decimals. An empty cell is a missing one";
        is_changed | text(ui, "Rows", about, &mut self.rows, ROWS_TEXT_MAX)
    }

    /// The table typed, or what keeps it from being one.
    pub(super) fn read(&self) -> Result<Made, String> {
        let path = path_under(DataRoot::Data, &self.path)?;
        if self.columns.is_empty() {
            return Err("A table has at least one column".to_owned());
        }
        let cells = self.cells()?;
        let columns = self.columns.iter().enumerate().map(|(at, column)| {
            let mut held = cells.iter().filter_map(|row| row.get(at)).filter(|cell| !cell.is_empty());
            column.read(at, held.all(|cell| number(cell).is_some()))
        });
        let columns = columns.collect::<Result<Vec<_>, _>>()?;
        for (at, column) in columns.iter().enumerate() {
            if columns.iter().take(at).any(|other| other.name == column.name) {
                return Err(format!("Two columns are called \"{}\"", sw_panels::shown_name(&column.name.0)));
            }
        }
        let rows = cells.iter().map(|row| row_of(row, &columns)).collect::<Result<Vec<_>, _>>()?;
        let new = NewDatasetOwned {
            path,
            shape: NewShapeOwned::Table { columns: MaxLen::new(columns).map_err(|why| why.to_string())? },
            conditions: MaxLen::default(),
            note: MaxLen::default(),
            replace: false,
        };
        Ok(Made { new, rows })
    }

    /// The cells of each row, one for each column.
    fn cells(&self) -> Result<Vec<Vec<&str>>, String> {
        let columns = self.columns.len();
        let lines = self.rows.lines().enumerate().filter(|(_, line)| !line.trim().is_empty());
        let rows = lines.map(|(at, line)| {
            let apart = ['\t', ';', ','].into_iter().find(|apart| line.contains(*apart)).unwrap_or(',');
            let cells: Vec<&str> = line.split(apart).map(str::trim).collect();
            let is_right = cells.len() == columns;
            is_right.then_some(cells).ok_or_else(|| {
                let place = at.saturating_add(1);
                format!("Line {place} of the rows has {} cells, the table has {columns} columns", line.split(apart).count())
            })
        });
        let rows = rows.collect::<Result<Vec<_>, _>>()?;
        if rows.len() > ROWS_PAGE_MAX {
            return Err(format!("At most {ROWS_PAGE_MAX} rows are typed here: import a longer table"));
        }
        Ok(rows)
    }
}

impl TypedColumn {
    /// The column at `at`, whose cells are numbers where `is_number`, else texts that name the row.
    fn read(&self, at: usize, is_number: bool) -> Result<NewColumnOwned, String> {
        let place = at.saturating_add(1);
        let (name, unit) = (self.name.trim(), self.unit.trim());
        if name.is_empty() {
            return Err(format!("Column {place} has no name yet"));
        }
        if !is_number && !unit.is_empty() {
            return Err(format!("Column {place} has a unit, and a cell that is no number"));
        }
        let (kind, role) = match (is_number, at) {
            (false, _) => (CellKindOwned::Text, ColumnRoleOwned::Label),
            (true, 0) => (CellKindOwned::Number, ColumnRoleOwned::Independent),
            (true, _) => (CellKindOwned::Number, ColumnRoleOwned::Measured),
        };
        Ok(NewColumnOwned {
            name: ColumnNameOwned(MaxLen::new(name.to_owned()).map_err(|_long| format!("A name has at most {DATA_NAME_MAX} bytes"))?),
            unit: MaxLen::new(unit.to_owned()).map_err(|_long| format!("A unit has at most {UNIT_MAX} bytes"))?,
            kind,
            role,
        })
    }
}

/// The number `cell` says; one that is not finite is none.
fn number(cell: &str) -> Option<f64> {
    cell.parse::<f64>().ok().filter(|number| number.is_finite())
}

fn row_of(cells: &[&str], columns: &[NewColumnOwned]) -> Result<NewRowOwned, String> {
    let cells = cells.iter().zip(columns).map(|(cell, column)| match (&column.kind, number(cell)) {
        _ if cell.is_empty() => Ok(DataCellOwned::Missing),
        (CellKindOwned::Number, Some(number)) => Ok(DataCellOwned::Number(number)),
        _ => MaxLen::new((*cell).to_owned()).map(DataCellOwned::Text).map_err(|why| why.to_string()),
    });
    let cells = cells.collect::<Result<Vec<_>, _>>()?;
    Ok(NewRowOwned { cells: MaxLen::new(cells).map_err(|why| why.to_string())? })
}

impl Made {
    /// Makes the table and its rows in the project of `api`; answers its path. Where the rows are refused, the table begun
    /// for them goes again, so that the form can be saved once more.
    pub(super) fn make(self, api: &Api) -> Sent {
        let Self { new, rows } = self;
        sw_panels::run(api, Spec::command("data.create"), move |caller| {
            let (new, rows) = (new.clone(), rows.clone());
            async move {
                let path = new.path.clone();
                caller.data().create(&caller.cx(), new).await?;
                match fill(&caller, &path, rows).await {
                    Ok(()) => Ok(Done::Pick(path)),
                    Err(why) if is_of_another(&why) => Err(why.into()),
                    Err(why) => Err(take_back(&caller, path, why.into()).await),
                }
            }
        })
    }
}

/// Puts `rows` into the table begun at `path` and ends it.
async fn fill(caller: &Caller, path: &DataPathOwned, rows: Vec<NewRowOwned>) -> Result<(), CallError<DataError>> {
    let (data, cx) = (caller.data(), caller.cx());
    if !rows.is_empty() {
        let rows = MaxLen::new(rows).expect("read takes no more than ROWS_PAGE_MAX");
        data.append(&cx, path.clone(), None, NewCellsOwned::Rows(rows)).await?;
    }
    data.finish(&cx, path.clone()).await
}

/// Whether `why` says that what lies at the path is not the table begun: somebody took its place, or it is gone.
fn is_of_another(why: &CallError<DataError>) -> bool {
    use TableError::{Finished, OtherWriter};
    matches!(
        why,
        CallError::Api(DataError::Path { .. } | DataError::Table { why: Finished | OtherWriter { .. } })
    )
}

/// Removes the table begun at `path`, which failed by `why`. Answers what to tell.
async fn take_back(caller: &Caller, path: DataPathOwned, why: Failed) -> Failed {
    let (data, cx) = (caller.data(), caller.cx());
    // a table being filled holds its path also once it is removed, so it ends first; one whose end failed has ended
    let _ended = data.finish(&cx, path.clone()).await;
    let paths = MaxLen::new(vec![path]).expect("one path is within PATHS_MAX");
    match data.remove(&cx, paths).await {
        Ok(()) => why,
        Err(left) => Failed::new(format!("{why}. The table begun is still in the list: {left}")),
    }
}

/// A field of one line in a row of fields, called `label`; whether it was changed.
fn cell(ui: &mut Ui, (at, label): (usize, String), width: f32, typed: &mut String) -> bool {
    let is_unit = label.starts_with("Unit");
    let field = TextEdit::singleline(typed)
        .id_salt(("sw_data_ui.edit.column", at, is_unit))
        .hint_text(if is_unit { "mA" } else { "load current" })
        .char_limit(DATA_NAME_MAX)
        .desired_width(width);
    let field = ui.add(field);
    name(ui, field.id, &label);
    let is_changed = field.changed();
    let about = if is_unit {
        "The symbol of its unit; empty for none and for texts"
    } else {
        "No two columns have the same name"
    };
    Tip::new(label).text(about).show(field);
    is_changed
}

#[cfg(test)]
mod tests {
    use super::{TypedColumn, TypedTable};
    use sw_api::sw_data_api::{CellKindOwned, DataCellOwned, NewShapeOwned};

    fn typed(columns: &[(&str, &str)], rows: &str) -> TypedTable {
        let columns = columns
            .iter()
            .map(|(name, unit)| TypedColumn { name: (*name).to_owned(), unit: (*unit).to_owned() });
        TypedTable {
            path: "gain".to_owned(),
            columns: columns.collect(),
            rows: rows.to_owned(),
        }
    }

    #[test]
    fn rows_are_read_with_the_kinds_their_cells_have() {
        let made = typed(&[("load", "A"), ("board", "")], "0.5; B3\n\n1.5;\n").read().expect("a table");
        let NewShapeOwned::Table { columns } = &made.new.shape else {
            panic!("a table")
        };
        assert_eq!((&columns[0].kind, &columns[1].kind), (&CellKindOwned::Number, &CellKindOwned::Text));
        assert_eq!(made.rows.len(), 2, "an empty line is no row");
        assert_eq!(made.rows[0].cells[0], DataCellOwned::Number(0.5));
        assert_eq!(made.rows[1].cells[1], DataCellOwned::Missing);
    }

    #[test]
    fn what_is_no_table_yet_says_why() {
        let why = |columns: &[(&str, &str)], rows: &str| typed(columns, rows).read().expect_err("not yet");
        assert_eq!(why(&[("a", ""), ("", "")], ""), "Column 2 has no name yet");
        assert_eq!(why(&[("a", ""), ("a", "")], ""), "Two columns are called \"a\"");
        assert_eq!(why(&[("a", "V")], "high"), "Column 1 has a unit, and a cell that is no number");
        assert_eq!(why(&[("a", ""), ("b", "")], "1,2\n1"), "Line 2 of the rows has 1 cells, the table has 2 columns");
    }
}
