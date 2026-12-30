//! The table that goes from step to step.
//!
//! What a step makes for each row of it is put beside its columns, or in the place of the one it replaces, under the name that
//! had, so that the next step finds it. A table with rows of its own takes its place where it replaces a column of it, as
//! resampling does; else it is a further table of the result, as a list of bands is.

use eventfull_dataset::{
    Column, ColumnIndex, Columns, Condition, Conditions, DatasetError, HeldTable, NAME_BYTES_MAX, Role, TableSource as _, Values,
};
use eventfull_step_api::{Relation, Rows};
use eventfull_table_api::ColumnAt;
use sw_step_run::MadeTable;

/// The table on hand, and the further tables made so far.
pub(crate) struct Hand {
    pub(crate) table: HeldTable,
    /// Whether a step changed it.
    pub(crate) is_changed: bool,
    pub(crate) beside: Vec<(String, HeldTable)>,
}

/// A table that went into a step.
pub(crate) struct Sent {
    /// It is the one on hand.
    pub(crate) is_on_hand: bool,
    /// Its columns that went in.
    pub(crate) columns: Vec<ColumnIndex>,
}

/// The column on hand that `at` of what was `sent` is.
fn on_hand(sent: &[Sent], at: ColumnAt) -> Option<ColumnIndex> {
    let table = sent.get(usize::from(at.table)).filter(|table| table.is_on_hand)?;
    table.columns.get(usize::from(at.column)).copied()
}

/// The column on hand whose place the column with `relation` takes.
fn replaced(sent: &[Sent], relation: Relation) -> Option<ColumnIndex> {
    match relation {
        Relation::Replaces(at) => on_hand(sent, at),
        _ => None,
    }
}

impl Hand {
    pub(crate) const fn new(table: HeldTable) -> Self {
        Self { table, is_changed: false, beside: Vec::new() }
    }

    /// Takes in what a step `made` of the tables `sent`, and answers what of the table on hand is gone, in sentences of the app.
    ///
    /// # Errors
    ///
    /// What was made is no table beside the other columns.
    pub(crate) fn take(&mut self, sent: &[Sent], made: Vec<MadeTable>) -> Result<Vec<String>, DatasetError> {
        let is_in_its_place = |made: &MadeTable| made.relations.iter().any(|relation| replaced(sent, *relation).is_some());
        let mut made = made;
        let own = made
            .iter()
            .position(|made| !self.has_its_rows(sent, made) && is_in_its_place(made))
            .map(|at| made.remove(at));
        let mut said = Vec::new();
        // what is told of the old rows goes beside with them
        let mut old = None;
        if let Some(own) = own {
            old = Some(Self::new(self.table.clone()));
            said.extend(self.in_its_place(sent, &own)?);
        }
        for made in made {
            let hand = old.as_mut().unwrap_or(self);
            if hand.has_its_rows(sent, &made) {
                said.extend(hand.beside_its_columns(sent, &made)?);
                if let Some(old) = &old {
                    self.beside.push((made.name, old.table.clone()));
                }
            } else {
                self.beside.push((made.name, made.table));
            }
        }
        Ok(said)
    }

    /// Whether `made` has a row for each one on hand.
    fn has_its_rows(&self, sent: &[Sent], made: &MadeTable) -> bool {
        let is_on_hand = |table: u16| sent.get(usize::from(table)).is_some_and(|sent| sent.is_on_hand);
        matches!(made.rows, Rows::Of { table } if is_on_hand(table)) && made.table.row_count() == self.table.row_count()
    }

    /// Puts the columns of `made`, a cell for each row on hand, beside or in the place of those there.
    fn beside_its_columns(&mut self, sent: &[Sent], made: &MadeTable) -> Result<Option<String>, DatasetError> {
        let mut columns: Vec<Column> = self.table.columns().iter().cloned().collect();
        let mut cells = Vec::with_capacity(columns.len());
        for at in self.table.columns().places() {
            cells.push(self.table.cells(at)?.clone());
        }
        let taken: Vec<Option<ColumnIndex>> = places(sent, made);
        let names = names(&self.table, &taken, made, columns.iter().map(|column| column.name.clone()).collect());
        for ((column, at), place) in made.table.columns().iter().zip(made.table.columns().places()).zip(&taken) {
            let column = renamed(column, made.table.columns(), &names, &names[at.get() as usize]);
            let values = made.table.cells(at)?.clone();
            match place.map(|place| place.get() as usize) {
                Some(place) => {
                    columns[place] = column;
                    cells[place] = values;
                }
                None => {
                    columns.push(column);
                    cells.push(values);
                }
            }
        }
        let said = no_wrong_errors(&mut columns);
        self.put(columns, conditions(&self.table, made)?, cells)?;
        Ok(said)
    }

    /// Puts `made`, which has rows of its own, in the place of the table on hand.
    fn in_its_place(&mut self, sent: &[Sent], made: &MadeTable) -> Result<Option<String>, DatasetError> {
        let taken = places(sent, made);
        let names = names(&self.table, &taken, made, Vec::new());
        let all = made.table.columns();
        let mut columns: Vec<Column> = all.iter().zip(&names).map(|(column, name)| renamed(column, all, &names, name)).collect();
        let cells = all.places().into_iter().map(|at| made.table.cells(at).cloned()).collect::<Result<Vec<_>, _>>()?;
        let gone = self.table.columns().iter().zip(self.table.columns().places());
        let gone: Vec<&str> = gone.filter(|(_, at)| !taken.contains(&Some(*at))).map(|(column, _)| column.name.as_str()).collect();
        let said = (!gone.is_empty()).then(|| format!("The rows are others now, so these columns are left out: {}.", gone.join(", ")));
        let wrong = no_wrong_errors(&mut columns);
        self.put(columns, conditions(&self.table, made)?, cells)?;
        Ok(match (said, wrong) {
            (Some(said), Some(wrong)) => Some(format!("{said} {wrong}")),
            (said, wrong) => said.or(wrong),
        })
    }

    fn put(&mut self, columns: Vec<Column>, conditions: Conditions, cells: Vec<Values>) -> Result<(), DatasetError> {
        self.table = HeldTable::new(Columns::new(columns)?, conditions, cells)?;
        self.is_changed = true;
        Ok(())
    }
}

/// The column on hand that each column of `made` takes the place of. A second one for the same place is a new column.
fn places(sent: &[Sent], made: &MadeTable) -> Vec<Option<ColumnIndex>> {
    let mut places: Vec<Option<ColumnIndex>> = Vec::new();
    for relation in &made.relations {
        let place = replaced(sent, *relation).filter(|place| !places.contains(&Some(*place)));
        places.push(place);
    }
    places
}

/// The name each column of `made` has on hand: that of the column whose place it takes, else its own, with a number where it
/// is among `used` already. An axis that is another quantity by now has its own name too: wavelengths are no `Shift`.
fn names(hand: &HeldTable, taken: &[Option<ColumnIndex>], made: &MadeTable, mut used: Vec<String>) -> Vec<String> {
    let old = |place: &Option<ColumnIndex>, new: &Column| {
        let old = place.and_then(|place| hand.columns().get(place).ok())?;
        let is_another = new.role == Role::Independent && new.unit.factor_to(&old.unit).is_none();
        (!is_another).then(|| old.name.clone())
    };
    used.extend(taken.iter().zip(made.table.columns().iter()).filter_map(|(place, column)| old(place, column)));
    let mut names = Vec::new();
    for (column, place) in made.table.columns().iter().zip(taken) {
        let name = old(place, column).unwrap_or_else(|| {
            let name = unused(&column.name, &used);
            used.push(name.clone());
            name
        });
        names.push(name);
    }
    names
}

/// `name`, or the first of `name 2`, `name 3` and so on that is not among `used`.
pub(crate) fn unused(name: &str, used: &[String]) -> String {
    let with = |number: usize| {
        let end = format!(" {number}");
        let own = &name[..name.floor_char_boundary(NAME_BYTES_MAX - end.len())];
        format!("{own}{end}")
    };
    let is_free = |name: &String| !used.contains(name);
    let numbered = (2..=used.len() + 2).map(with);
    std::iter::once(name.to_owned())
        .chain(numbered)
        .find(is_free)
        .unwrap_or_else(|| with(used.len() + 2))
}

/// `column` of the columns `all` under `name`, as an error of a column by the name that has in `names`.
fn renamed(column: &Column, all: &Columns, names: &[String], name: &str) -> Column {
    let role = match &column.role {
        Role::ErrorOf(of) => {
            let place = all.find(of).ok().and_then(|at| names.get(at.get() as usize));
            Role::ErrorOf(place.unwrap_or(of).clone())
        }
        role => role.clone(),
    };
    Column { name: name.to_owned(), role, ..column.clone() }
}

/// Makes a measured column of each that says how far another may be off which it cannot be the error of any more: that one is
/// gone, or has another unit or other cells by now.
fn no_wrong_errors(columns: &mut [Column]) -> Option<String> {
    let is_error = |column: &Column, of: &str| {
        let of = columns.iter().find(|other| other.name == of);
        of.is_some_and(|of| of.is_number() && column.is_number() && column.unit.factor_to(&of.unit).is_some())
    };
    let is_wrong = |column: &Column| matches!(&column.role, Role::ErrorOf(of) if !is_error(column, of));
    let wrong: Vec<usize> = columns.iter().enumerate().filter(|(_, column)| is_wrong(column)).map(|(at, _)| at).collect();
    for at in &wrong {
        columns[*at].role = Role::Measured;
    }
    let names: Vec<&str> = wrong.iter().map(|at| columns[*at].name.as_str()).collect();
    (!names.is_empty()).then(|| format!("These columns no longer say how far another may be off: {}.", names.join(", ")))
}

/// The conditions of the table on hand with those of `made`, which count where both have one of a name.
fn conditions(hand: &HeldTable, made: &MadeTable) -> Result<Conditions, DatasetError> {
    let new = made.table.conditions();
    let old = hand.conditions().iter().filter(|condition| new.get(&condition.name).is_none());
    Conditions::new(old.chain(new.iter()).cloned().collect::<Vec<Condition>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error_of(name: &str, unit: &str, of: &str) -> Column {
        Column { role: Role::ErrorOf(of.into()), ..Column::number(name, unit) }
    }

    fn table(columns: Vec<Column>) -> HeldTable {
        let cells = columns.iter().map(|_| Values::Numbers(vec![1.0, 2.0])).collect();
        HeldTable::new(Columns::new(columns).expect("columns"), Conditions::default(), cells).expect("a table")
    }

    /// A table of a step with a row for each on hand.
    fn made(columns: Vec<Column>, relations: Vec<Relation>) -> MadeTable {
        MadeTable {
            name: "Made".into(),
            rows: Rows::Of { table: 0 },
            relations,
            table: table(columns),
        }
    }

    /// All columns of `hand`, as they go into a step.
    fn sent(hand: &Hand) -> [Sent; 1] {
        [Sent { is_on_hand: true, columns: hand.table.columns().places() }]
    }

    fn at(column: u16) -> ColumnAt {
        ColumnAt { table: 0, column }
    }

    #[test]
    fn a_column_that_takes_a_place_takes_its_name_and_errors_follow() {
        let mut hand = Hand::new(table(vec![Column::number("y", "V"), error_of("dy", "mV", "y")]));
        let columns = vec![Column::number("smooth", "V"), error_of("dy", "V", "smooth")];
        let made = made(columns, vec![Relation::Replaces(at(0)), Relation::New]);
        let said = hand.take(&sent(&hand), vec![made]).expect("columns that stand together");
        assert_eq!(said, Vec::<String>::new());
        let has: Vec<_> = hand.table.columns().iter().map(|column| (column.name.as_str(), &column.role)).collect();
        let of_y = Role::ErrorOf("y".into());
        assert_eq!(has, [("y", &Role::Measured), ("dy", &of_y), ("dy 2", &of_y)]);
    }

    #[test]
    fn an_axis_of_another_quantity_has_its_own_name() {
        let axis = |name: &str, unit: &str| Column::number(name, unit).role(Role::Independent);
        for (unit, name) in [("V", "Wavelength"), ("nm", "Shift")] {
            let mut hand = Hand::new(table(vec![axis("Shift", "mm"), Column::number("y", "V")]));
            let made = made(vec![axis("Wavelength", unit)], vec![Relation::Replaces(at(0))]);
            hand.take(&sent(&hand), vec![made]).expect("columns that stand together");
            let names: Vec<&str> = hand.table.columns().iter().map(|column| column.name.as_str()).collect();
            assert_eq!(names, [name, "y"], "an axis in {unit}");
        }
    }

    #[test]
    fn an_error_of_another_unit_is_told_and_measured() {
        let mut hand = Hand::new(table(vec![Column::number("y", "V"), error_of("dy", "V", "y")]));
        let made = made(vec![Column::number("y", "")], vec![Relation::Replaces(at(0))]);
        let said = hand.take(&sent(&hand), vec![made]).expect("columns that stand together");
        assert!(said.len() == 1 && said[0].contains("dy"), "{said:?}");
        assert!(hand.table.columns().iter().all(|column| column.role == Role::Measured));
    }

    #[test]
    fn a_name_in_use_gets_a_number_within_its_limit() {
        let used = ["a".to_owned(), "a 2".to_owned()];
        assert_eq!((unused("a", &used), unused("b", &used)), ("a 3".into(), "b".into()));
        let long = "ä".repeat(NAME_BYTES_MAX / 2);
        let numbered = unused(&long, core::slice::from_ref(&long));
        assert!(numbered.len() <= NAME_BYTES_MAX && numbered.ends_with(" 2"), "{numbered}");
    }
}
