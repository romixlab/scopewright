//! Which columns of the table go into a step: proposed by role and kind, changed by the person.

use eventfull_dataset::{Column, ColumnIndex, Columns};
use eventfull_step_api::{InputInfoOwned, KindNeeded, StepInfoOwned};
use eventfull_table_api::ColumnAt;
use sw_step_run::{has_kind, proposed};

/// What goes into one input of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Given {
    /// The input, 0 the first of the step.
    pub(super) input: u16,
    /// The columns, each with the need it is for, those of the first need first.
    pub(super) columns: Vec<(ColumnIndex, u16)>,
}

/// The column that `at` names in a request of `given`.
pub(super) fn column_at(given: &[Given], at: ColumnAt) -> Option<ColumnIndex> {
    given_at(given, at).map(|(_, column, _)| column)
}

/// The input, the column and the need that `at` names in a request of `given`.
pub(super) fn given_at(given: &[Given], at: ColumnAt) -> Option<(u16, ColumnIndex, u16)> {
    let given = given.get(usize::from(at.table))?;
    let (column, need) = given.columns.get(usize::from(at.column))?;
    Some((given.input, *column, *need))
}

/// The columns chosen for one input.
#[derive(Debug, Clone)]
pub(super) struct Picks {
    /// Whether the input is used: one a step can do without starts unused.
    pub(super) is_used: bool,
    /// The columns of each need, in the order of the needs.
    pub(super) needs: Vec<Vec<ColumnIndex>>,
}

/// The columns chosen for a step, one [Picks] per input.
#[derive(Debug, Clone)]
pub(super) struct Choice(pub(super) Vec<Picks>);

impl Choice {
    /// What the roles and kinds of `columns` propose for the step `info`.
    pub(super) fn proposed(info: &StepInfoOwned, columns: &Columns) -> Self {
        let picks = info.inputs.iter().map(|input| Picks {
            is_used: input.tables_min > 0,
            needs: proposed(&input.needs, columns),
        });
        Self(picks.collect())
    }

    /// What goes into the step, or why it can't run yet.
    pub(super) fn given(&self, info: &StepInfoOwned) -> Result<Vec<Given>, String> {
        let mut given = Vec::new();
        for ((input, picks), at) in info.inputs.iter().zip(&self.0).zip(0u16..) {
            if input.tables_min > 1 {
                let label = sw_panels::shown_name(&input.label);
                return Err(format!("\"{label}\" takes {} tables or more, and one is open here.", input.tables_min));
            }
            if picks.is_used {
                given.push(Given { input: at, columns: whole(input, picks)? });
            }
        }
        Ok(given)
    }
}

/// The columns of `picks` in the order of the needs, or which need lacks one.
fn whole(input: &InputInfoOwned, picks: &Picks) -> Result<Vec<(ColumnIndex, u16)>, String> {
    let mut columns = Vec::new();
    for ((need, picked), at) in input.needs.iter().zip(&picks.needs).zip(0u16..) {
        if picked.len() < usize::from(need.columns_min) {
            return Err(format!("Choose a column for \"{}\".", sw_panels::shown_name(&need.label)));
        }
        columns.extend(picked.iter().map(|column| (*column, at)));
    }
    Ok(columns)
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

    #[test]
    fn a_column_of_another_kind_or_in_use_says_why_it_is_off() {
        let text = refusal(&Column::label("board"), KindNeeded::Number, false).expect("it holds texts");
        assert!(text.contains("takes numbers"), "{text}");
        assert!(refusal(&Column::number("a", ""), KindNeeded::Number, true).is_some());
        assert_eq!(refusal(&Column::number("a", ""), KindNeeded::Number, false), None);
    }
}
