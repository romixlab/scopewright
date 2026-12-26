//! Which columns of the table go into a step: proposed by role and kind, changed by the person.

use eventfull_dataset::{Column, ColumnIndex, ColumnKind, Columns, Role};
use eventfull_step_api::{InputInfoOwned, KindNeeded, NeedOwned, RoleNeeded, StepInfoOwned};
use eventfull_table_api::ColumnAt;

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

/// The needs in the order they choose: what is set first, an error after what it is of, and what takes any column last.
const fn turn(role: RoleNeeded) -> u8 {
    match role {
        RoleNeeded::Independent => 0,
        RoleNeeded::Measured => 1,
        RoleNeeded::Label => 2,
        RoleNeeded::ErrorOf => 3,
        RoleNeeded::Any => 4,
        RoleNeeded::Unknown(_) => 5,
    }
}

fn proposed(needs: &[NeedOwned], columns: &Columns) -> Vec<Vec<ColumnIndex>> {
    let mut picks = vec![Vec::new(); needs.len()];
    let mut turns: Vec<_> = needs.iter().enumerate().collect();
    turns.sort_by_key(|(_, need)| turn(need.role));
    for (at, need) in turns {
        let used: Vec<ColumnIndex> = picks.iter().flatten().copied().collect();
        if let Some(picks) = picks.get_mut(at) {
            *picks = proposed_for(need, columns, &used);
        }
    }
    picks
}

/// Those of the need's role first, then others of its kind where it can't do without. An error column is proposed also where
/// it is not required: it is there to be used.
fn proposed_for(need: &NeedOwned, columns: &Columns, used: &[ColumnIndex]) -> Vec<ColumnIndex> {
    let least = usize::from(need.columns_min);
    let is_error = matches!(need.role, RoleNeeded::ErrorOf);
    let wanted = if is_error {
        least.max(1).min(usize::from(need.columns_max))
    } else {
        least
    };
    let named = |at: &ColumnIndex| columns.get(*at).ok().map(|column| column.name.as_str());
    let of_used: Vec<&str> = used.iter().filter_map(named).collect();
    let free = |at: &ColumnIndex| !used.contains(at) && columns.get(*at).is_ok_and(|column| has_kind(column, need.kind));
    let free: Vec<_> = columns.places().into_iter().filter(free).collect();
    let is_of_role = |at: &ColumnIndex| columns.get(*at).is_ok_and(|column| has_role(column, need.role, &of_used));
    let (first, rest): (Vec<_>, Vec<_>) = free.into_iter().partition(is_of_role);
    let mut picked: Vec<_> = first.into_iter().take(wanted).collect();
    let lacking = least.saturating_sub(picked.len());
    picked.extend(rest.into_iter().take(lacking));
    picked
}

/// Whether the cells of `column` are what a need of `kind` takes.
fn has_kind(column: &Column, kind: KindNeeded) -> bool {
    match kind {
        KindNeeded::Number => column.is_number(),
        KindNeeded::Date => matches!(column.kind, ColumnKind::Date),
        KindNeeded::Text => matches!(column.kind, ColumnKind::Text | ColumnKind::Choice(_)),
        KindNeeded::Unknown(_) => false,
    }
}

fn has_role(column: &Column, role: RoleNeeded, used: &[&str]) -> bool {
    match role {
        RoleNeeded::Any => true,
        RoleNeeded::Independent => column.role == Role::Independent,
        RoleNeeded::Measured => column.role == Role::Measured,
        RoleNeeded::ErrorOf => matches!(&column.role, Role::ErrorOf(of) if used.contains(&of.as_str())),
        RoleNeeded::Label => column.role == Role::Label,
        RoleNeeded::Unknown(_) => false,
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

    fn need(role: RoleNeeded, least: u16) -> NeedOwned {
        NeedOwned {
            label: "Need".into(),
            kind: KindNeeded::Number,
            role,
            columns_min: least,
            columns_max: 1,
        }
    }

    fn columns(columns: Vec<Column>) -> Columns {
        Columns::new(columns).expect("columns of a table")
    }

    fn places(picks: &[Vec<ColumnIndex>]) -> Vec<Vec<u32>> {
        picks.iter().map(|need| need.iter().map(|at| at.get()).collect()).collect()
    }

    #[test]
    fn roles_choose_before_the_order_of_the_columns() {
        let columns = columns(vec![
            Column::label("board"),
            Column::number("counts", ""),
            Column::number("off by", "").role(Role::ErrorOf("counts".into())),
            Column::number("shift", "1/cm").role(Role::Independent),
        ]);
        let needs = [
            need(RoleNeeded::Any, 0),
            need(RoleNeeded::ErrorOf, 0),
            need(RoleNeeded::Measured, 1),
            need(RoleNeeded::Independent, 1),
        ];
        assert_eq!(places(&proposed(&needs, &columns)), [vec![], vec![2], vec![1], vec![3]]);
    }

    #[test]
    fn a_required_need_takes_another_column_of_its_kind_and_none_twice() {
        let columns = columns(vec![Column::label("board"), Column::number("a", ""), Column::number("b", "")]);
        let needs = [
            need(RoleNeeded::Independent, 1),
            need(RoleNeeded::Measured, 1),
            need(RoleNeeded::Any, 1),
        ];
        assert_eq!(places(&proposed(&needs, &columns)), [vec![1], vec![2], vec![]]);
    }

    #[test]
    fn a_column_of_another_kind_or_in_use_says_why_it_is_off() {
        let text = refusal(&Column::label("board"), KindNeeded::Number, false).expect("it holds texts");
        assert!(text.contains("takes numbers"), "{text}");
        assert!(refusal(&Column::number("a", ""), KindNeeded::Number, true).is_some());
        assert_eq!(refusal(&Column::number("a", ""), KindNeeded::Number, false), None);
    }
}
