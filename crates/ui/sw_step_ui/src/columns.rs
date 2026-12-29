//! Which tables go into each input of a step, and which of their columns: proposed by role and kind, changed by the person.

use super::tables::{TABLES_MAX, TableId, Tables};
use eventfull_dataset::{Column, ColumnIndex, Columns};
use eventfull_step_api::{InputInfoOwned, KindNeeded, StepInfoOwned};
use eventfull_table_api::ColumnAt;
use sw_step_run::{has_kind, proposed};
use ww_si::Count;
use ww_si::units::Item;

/// What goes into a step of one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Given {
    /// The input, 0 the first of the step.
    pub(super) input: u16,
    pub(super) table: TableId,
    /// The columns, each with the need it is for, those of the first need first.
    pub(super) columns: Vec<(ColumnIndex, u16)>,
}

/// The table and the column that `at` names in a request of `given`.
pub(super) fn column_at(given: &[Given], at: ColumnAt) -> Option<(TableId, ColumnIndex)> {
    given_at(given, at).map(|(given, column, _)| (given.table, column))
}

/// What went in of the table, the column and the need that `at` names in a request of `given`.
pub(super) fn given_at(given: &[Given], at: ColumnAt) -> Option<(&Given, ColumnIndex, u16)> {
    let given = given.get(usize::from(at.table))?;
    let (column, need) = given.columns.get(usize::from(at.column))?;
    Some((given, *column, *need))
}

/// The columns chosen of one table for an input.
#[derive(Debug, Clone)]
pub(super) struct Picked {
    pub(super) table: TableId,
    /// The columns of each need, in the order of the needs.
    pub(super) needs: Vec<Vec<ColumnIndex>>,
}

impl Picked {
    pub(super) fn new(input: &InputInfoOwned, table: TableId, columns: &Columns) -> Self {
        Self { table, needs: proposed(&input.needs, columns) }
    }

    /// The columns in the order of the needs.
    pub(super) fn columns(&self) -> Vec<(ColumnIndex, u16)> {
        let needs = self.needs.iter().zip(0u16..);
        needs.flat_map(|(picked, need)| picked.iter().map(move |column| (*column, need))).collect()
    }

    /// The need of `input` that lacks a column of the table, in a sentence.
    pub(super) fn lack(&self, input: &InputInfoOwned) -> Option<String> {
        let mut needs = input.needs.iter().zip(&self.needs);
        let lacking = needs.find(|(need, picked)| picked.len() < usize::from(need.columns_min));
        lacking.map(|(need, _)| format!("Choose a column for \"{}\".", sw_panels::shown_name(&need.label)))
    }
}

/// The tables chosen for one input.
#[derive(Debug, Clone)]
pub(super) struct Picks {
    /// Whether the input is used: one a step can do without starts unused.
    pub(super) is_used: bool,
    pub(super) tables: Vec<Picked>,
}

/// The tables and columns chosen for a step, one [Picks] per input.
#[derive(Debug, Clone)]
pub(super) struct Choice(pub(super) Vec<Picks>);

/// Which of so many `tables` go into each input of the step `info`: as many as each needs, then the rest where there is room.
/// One table stands for every input that takes one, as its columns do.
///
/// # Errors
///
/// The step takes more tables or fewer, as a reason for a control that is off.
pub(super) fn spread(info: &StepInfoOwned, tables: Count<Item, u64>) -> Result<Vec<Vec<usize>>, String> {
    let most: usize = info.inputs.iter().map(|input| usize::from(input.tables_max)).sum();
    let count = tables.get() as usize;
    if count > 1 && count > most {
        let takes = if most == 1 {
            "one table".to_owned()
        } else {
            format!("{most} tables at most")
        };
        return Err(format!("the step takes {takes}, and {count} are here. Take some out first"));
    }
    let mut next = 0..count;
    let mut all: Vec<Vec<usize>> = Vec::with_capacity(info.inputs.len());
    for input in &info.inputs {
        let least = usize::from(input.tables_min);
        let mut own: Vec<usize> = next.by_ref().take(least).collect();
        if own.is_empty() && least == 1 {
            own.push(0);
        }
        if own.len() < least {
            let label = sw_panels::shown_name(&input.label);
            return Err(format!("\"{label}\" takes {least} tables or more, and {} here. Add some first", are(tables)));
        }
        all.push(own);
    }
    for (own, input) in all.iter_mut().zip(&info.inputs) {
        let room = usize::from(input.tables_max).saturating_sub(own.len());
        own.extend(next.by_ref().take(room));
    }
    Ok(all)
}

/// So many `tables`, in the words after "and".
fn are(tables: Count<Item, u64>) -> String {
    match tables.get() {
        0 => "none is".to_owned(),
        1 => "one is".to_owned(),
        many => format!("{many} are"),
    }
}

impl Choice {
    /// `tables` spread over the inputs of the step `info`, with the columns that their roles and kinds propose. Tables that do
    /// not suit the step all go into its first input, which then says why.
    pub(super) fn proposed(info: &StepInfoOwned, tables: &Tables) -> Self {
        let all = tables.all();
        let spread = spread(info, Count::new(all.len() as u64)).unwrap_or_else(|_| {
            let inputs = info.inputs.iter().enumerate();
            inputs.map(|(at, _)| if at == 0 { (0..all.len()).collect() } else { Vec::new() }).collect()
        });
        let picks = info.inputs.iter().zip(spread).map(|(input, own)| {
            let is_used = input.tables_min > 0 || !own.is_empty();
            // the columns of an input that is not used yet are ready once it is
            let own = if own.is_empty() { vec![0] } else { own };
            let taken = own.iter().filter_map(|at| all.get(*at));
            let tables = taken.map(|taken| Picked::new(input, taken.id, taken.table.source.columns()));
            Picks { is_used, tables: tables.collect() }
        });
        Self(picks.collect())
    }

    /// What is chosen now, also where a need still lacks a column.
    pub(super) fn so_far(&self) -> Vec<Given> {
        let used = (0u16..).zip(&self.0).filter(|(_, picks)| picks.is_used);
        let given = used.flat_map(|(input, picks)| {
            picks
                .tables
                .iter()
                .map(move |picked| Given { input, table: picked.table, columns: picked.columns() })
        });
        given.collect()
    }

    /// What goes into the step of `tables`, or why it can't run yet.
    pub(super) fn given(&self, info: &StepInfoOwned, tables: &Tables) -> Result<Vec<Given>, String> {
        for (input, picks) in info.inputs.iter().zip(&self.0).filter(|(_, picks)| picks.is_used) {
            let (label, count) = (sw_panels::shown_name(&input.label), picks.tables.len());
            let (least, most) = (usize::from(input.tables_min).max(1), usize::from(input.tables_max));
            if count < least {
                let takes = if least == 1 {
                    "a table".to_owned()
                } else {
                    format!("{least} tables or more")
                };
                return Err(format!("\"{label}\" takes {takes}, and {} here. Add one.", are(Count::new(count as u64))));
            }
            if count > most {
                return Err(format!("\"{label}\" takes {most} tables at most, and {count} are here. Take some out."));
            }
            for picked in &picks.tables {
                if let Some(why) = self.why_not(input, picked, tables) {
                    return Err(why);
                }
            }
        }
        Ok(self.so_far())
    }

    /// Why what is `picked` for `input` can't go in, with the name of its table where there are several.
    pub(super) fn why_not(&self, input: &InputInfoOwned, picked: &Picked, tables: &Tables) -> Option<String> {
        let taken = tables.all().iter().find(|taken| taken.id == picked.table);
        let why = taken.and_then(|taken| taken.lost.clone()).or_else(|| picked.lack(input))?;
        Some(if tables.all().len() > 1 {
            format!("{}: {why}", tables.name(picked.table))
        } else {
            why
        })
    }

    /// Whether an input has the table `id`.
    pub(super) fn has(&self, id: TableId) -> bool {
        self.0.iter().any(|picks| picks.tables.iter().any(|picked| picked.table == id))
    }

    /// How many tables all inputs have, a table in two inputs counted twice.
    fn count(&self) -> Count<Item, u64> {
        Count::new(self.0.iter().map(|picks| picks.tables.len() as u64).sum())
    }

    /// Why the input at `at`, which is `input`, takes no further table.
    pub(super) fn off_to_add(&self, input: &InputInfoOwned, at: usize) -> Option<String> {
        let most = usize::from(input.tables_max);
        let count = self.0.get(at).map_or(0, |picks| picks.tables.len());
        if count >= most {
            let takes = if most == 1 {
                "one table".to_owned()
            } else {
                format!("{most} tables at most")
            };
            return Some(format!("it takes {takes}. Take one out first."));
        }
        (self.count().get() >= TABLES_MAX as u64).then(|| format!("a result names {TABLES_MAX} tables at most. Take one out first."))
    }

    /// Why no table can be taken out.
    pub(super) fn off_to_take_out(&self) -> Option<&'static str> {
        (self.count().get() <= 1).then_some("it is the only table here. Add another one first.")
    }

    /// Adds the table `id` with these `columns` to the input at `at`, which is `input`. Not where it is there already.
    pub(super) fn add(&mut self, input: &InputInfoOwned, at: usize, (id, columns): (TableId, &Columns)) {
        let Some(picks) = self.0.get_mut(at) else { return };
        picks.is_used = true;
        if !picks.tables.iter().any(|picked| picked.table == id) {
            picks.tables.push(Picked::new(input, id, columns));
        }
    }

    /// Takes the table `id` out of the input at `at`.
    pub(super) fn take_out(&mut self, at: usize, id: TableId) {
        if let Some(picks) = self.0.get_mut(at) {
            picks.tables.retain(|picked| picked.table != id);
        }
    }

    /// Puts the table `new` with these `columns` wherever the inputs of `info` have `old`, its columns proposed anew.
    pub(super) fn renew(&mut self, info: &StepInfoOwned, old: TableId, (new, columns): (TableId, &Columns)) {
        for (input, picks) in info.inputs.iter().zip(&mut self.0) {
            for picked in picks.tables.iter_mut().filter(|picked| picked.table == old) {
                *picked = Picked::new(input, new, columns);
            }
        }
    }
}

/// Why `column` can't stand for a need of `kind`; `None` where it can.
pub(super) fn refusal(column: &Column, kind: KindNeeded, is_used: bool) -> Option<String> {
    if !has_kind(column, kind) {
        let takes = match kind {
            KindNeeded::Number => "numbers",
            KindNeeded::Date => "dates",
            KindNeeded::Text => "texts",
            KindNeeded::Unknown(_) => "what a newer version of the app knows",
        };
        return Some(format!("it holds {}, and the step takes {takes} here.", column.kind.holds()));
    }
    is_used.then(|| "the step has it already. Choose another there first.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_step_api::InputInfoOwned;

    fn info(inputs: &[(u16, u16)]) -> StepInfoOwned {
        let inputs = inputs.iter().map(|(tables_min, tables_max)| InputInfoOwned {
            label: "Scans".into(),
            tables_min: *tables_min,
            tables_max: *tables_max,
            needs: Vec::new(),
        });
        StepInfoOwned {
            id: "made".into(),
            label: "Made".into(),
            about: String::new(),
            menu: String::new(),
            settings: Vec::new(),
            inputs: inputs.collect(),
            drawn: Vec::new(),
        }
    }

    #[test]
    fn one_table_stands_for_every_input_that_takes_one() {
        assert_eq!(spread(&info(&[(1, 1), (1, 1)]), Count::new(1)), Ok(vec![vec![0], vec![0]]));
        assert_eq!(
            spread(&info(&[(1, 1), (0, 1)]), Count::new(1)),
            Ok(vec![vec![0], vec![]]),
            "the second can stay out"
        );
    }

    #[test]
    fn several_tables_fill_what_is_needed_and_then_the_room() {
        assert_eq!(spread(&info(&[(1, 64)]), Count::new(3)), Ok(vec![vec![0, 1, 2]]));
        assert_eq!(spread(&info(&[(1, 2), (1, 1)]), Count::new(3)), Ok(vec![vec![0, 2], vec![1]]));
        assert_eq!(spread(&info(&[(1, 1), (0, 1)]), Count::new(2)), Ok(vec![vec![0], vec![1]]));
    }

    #[test]
    fn a_step_that_takes_more_or_fewer_tables_says_so() {
        let many = spread(&info(&[(1, 1)]), Count::new(3)).expect_err("it takes one");
        assert!(many.contains("takes one table, and 3 are here"), "{many}");
        let few = spread(&info(&[(2, 4)]), Count::new(1)).expect_err("it takes two");
        assert!(few.contains("takes 2 tables or more, and one is here"), "{few}");
    }

    #[test]
    fn a_column_of_another_kind_or_in_use_says_why_it_is_off() {
        let text = refusal(&Column::label("board"), KindNeeded::Number, false).expect("it holds texts");
        assert!(text.contains("takes numbers"), "{text}");
        assert!(refusal(&Column::number("a", ""), KindNeeded::Number, true).is_some());
        assert_eq!(refusal(&Column::number("a", ""), KindNeeded::Number, false), None);
    }
}
